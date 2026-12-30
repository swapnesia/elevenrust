//! Standard, scientific, programmer and unit converter modes, with history and memory.
use crate::gui::*;
use std::cell::{Cell, RefCell};
use winrust_common::t;

#[path = "calc_view.rs"]
mod view;

const FUNCS: [&str; 10] = ["sqrt", "asin", "acos", "atan", "sin", "cos", "tan", "abs", "log", "ln"];
const WORDS: [&str; 6] = ["exp", "pi", "xor", "and", "or", "e"];

/// Operators by rising precedence: or, xor, and, shifts, then + -, * /, ^, functions. Trigonometry is in degrees.
/// None = bad expression or no finite result.
pub fn eval(s: &str) -> Option<f64> {
    let s: Vec<_> = s.chars().map(math_width).filter(|c| !c.is_whitespace()).map(|c| match c {
        ',' => '.', '×' => '*', '÷' => '/', '−' => '-', _ => c,
    }).collect();
    if s.len() > 1000 {
        return None; // also bounds the recursion below
    }
    let mut p = Parser { s, i: 0, depth: 0 };
    let v = p.or()?;
    (p.i == p.s.len() && v.is_finite()).then_some(v)
}

fn int(v: f64) -> Option<i64> {
    (v.fract() == 0.0 && v.abs() < 9e15).then_some(v as i64)
}

struct Parser {
    s: Vec<char>,
    i: usize,
    depth: u32,
}

impl Parser {
    fn eat(&mut self, word: &str) -> bool {
        let n = word.chars().count();
        let hit = self.s.len() >= self.i + n && self.s[self.i..self.i + n].iter().copied().eq(word.chars());
        if hit {
            self.i += n;
        }
        hit
    }
    fn or(&mut self) -> Option<f64> {
        let mut v = self.xor()?;
        while self.eat("or") || self.eat("|") {
            v = (int(v)? | int(self.xor()?)?) as f64;
        }
        Some(v)
    }
    fn xor(&mut self) -> Option<f64> {
        let mut v = self.and()?;
        while self.eat("xor") {
            v = (int(v)? ^ int(self.and()?)?) as f64;
        }
        Some(v)
    }
    fn and(&mut self) -> Option<f64> {
        let mut v = self.shift()?;
        while self.eat("and") || self.eat("&") {
            v = (int(v)? & int(self.shift()?)?) as f64;
        }
        Some(v)
    }
    fn shift(&mut self) -> Option<f64> {
        let mut v = self.sum()?;
        loop {
            let left = self.eat("<<");
            if !left && !self.eat(">>") {
                return Some(v);
            }
            let (a, n) = (int(v)?, int(self.sum()?).filter(|n| (0..63).contains(n))?);
            v = if left { a.checked_mul(1i64 << n)? } else { a >> n } as f64;
        }
    }
    fn sum(&mut self) -> Option<f64> {
        let mut v = self.product()?;
        loop {
            if self.eat("+") {
                v += self.product()?;
            } else if self.eat("-") {
                v -= self.product()?;
            } else {
                return Some(v);
            }
        }
    }
    fn product(&mut self) -> Option<f64> {
        let mut v = self.unary()?;
        loop {
            if self.eat("*") {
                v *= self.unary()?;
            } else if self.eat("/") {
                v /= self.unary()?;
            } else if self.eat("mod") {
                let b = self.unary()?;
                let r = v % b;
                // Keep exact integer remainders; decimal roundoff can otherwise leave nearly a whole divisor.
                let slack = v.abs() * f64::EPSILON;
                v = if (v.fract() != 0.0 || b.fract() != 0.0) && slack < b.abs() * 1e-3
                    && (r.abs() <= slack || b.abs() - r.abs() <= slack) { 0.0 } else { r };
            } else {
                return Some(v);
            }
        }
    }
    fn unary(&mut self) -> Option<f64> {
        self.depth += 1;
        if self.depth > 100 {
            return None; // a pasted wall of brackets must not overflow the stack
        }
        let v = if self.eat("-") {
            -self.unary()?
        } else if self.eat("+") {
            self.unary()?
        } else if self.eat("~") {
            !int(self.unary()?)? as f64
        } else {
            self.power()?
        };
        self.depth -= 1;
        Some(v)
    }
    fn power(&mut self) -> Option<f64> {
        let mut v = self.atom()?;
        loop {
            if self.eat("%") {
                v /= 100.0;
            } else if self.eat("!") {
                let n = int(v).filter(|n| (0..=170).contains(n))?;
                v = (1..=n).map(|i| i as f64).product();
            } else {
                break;
            }
        }
        if self.eat("^") {
            v = v.powf(self.unary()?);
        }
        Some(v)
    }
    fn atom(&mut self) -> Option<f64> {
        for f in FUNCS {
            if self.eat(f) {
                let x = self.unary()?;
                return Some(match f {
                    "sqrt" => x.sqrt(),
                    // whole multiples of 180 come out as exactly zero
                    "sin" => round(x.to_radians().sin()),
                    "cos" => round(x.to_radians().cos()),
                    "tan" if round(x.to_radians().cos()) == 0.0 => return None,
                    "tan" => round(x.to_radians().tan()),
                    "asin" => x.asin().to_degrees(),
                    "acos" => x.acos().to_degrees(),
                    "atan" => x.atan().to_degrees(),
                    "abs" => x.abs(),
                    "log" => x.log10(),
                    _ => x.ln(),
                });
            }
        }
        if self.eat("√") {
            return Some(self.unary()?.sqrt());
        }
        if self.eat("exp") {
            return Some(self.unary()?.exp());
        }
        if self.eat("pi") || self.eat("π") {
            return Some(std::f64::consts::PI);
        }
        if self.eat("e") {
            return Some(std::f64::consts::E);
        }
        if self.eat("(") {
            let v = self.or()?;
            return self.eat(")").then_some(v);
        }
        for (prefix, radix) in [("0x", 16), ("0b", 2), ("0o", 8)] {
            if self.eat(prefix) {
                let start = self.i;
                // "0xffand1": the a of "and" is not a hex digit
                while self.s.get(self.i).is_some_and(|c| c.is_digit(radix)) && !self.s[self.i..].starts_with(&['a', 'n', 'd']) {
                    self.i += 1;
                }
                return i64::from_str_radix(&self.s[start..self.i].iter().collect::<String>(), radix).ok().map(|v| v as f64);
            }
        }
        let start = self.i;
        while self.s.get(self.i).is_some_and(|c| c.is_ascii_digit() || *c == '.') {
            self.i += 1;
        }
        if self.i > start && self.s.get(self.i).is_some_and(|c| matches!(c, 'E' | 'e')) {
            self.i += 1;
            if matches!(self.s.get(self.i), Some('+' | '-')) { self.i += 1; }
            let digits = self.i;
            while self.s.get(self.i).is_some_and(char::is_ascii_digit) { self.i += 1; }
            if digits == self.i { return None; }
        }
        self.s[start..self.i].iter().collect::<String>().parse().ok()
    }
}

fn round(v: f64) -> f64 {
    (v * 1e14).round() / 1e14
}

/// Fullwidth digits and math punctuation pasted or typed through an East Asian IME.
fn math_width(c: char) -> char {
    match c {
        '０'..='９' | '＋' | '－' | '＊' | '／' | '（' | '）' | '，' | '．' | '％' | '＾' | '！' | '＆' | '｜' | '～' | '＜' | '＞' | 'Ｅ' | 'ｅ'
            => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
        '。' => '.',
        _ => c,
    }
}

/// Recognize a decimal exponent (including a partially typed uppercase E), but not the E in hex digits.
fn exponent(s: &[char], i: usize, hex: bool) -> bool {
    let digit = |i: usize| s.get(i).is_some_and(char::is_ascii_digit);
    let signed = matches!(s.get(i + 1), Some('+' | '-' | '−'));
    let follows = match s[i] {
        'E' => digit(i + 1) || i + 1 == s.len() || signed && (digit(i + 2) || i + 2 == s.len()),
        'e' => digit(i + 1) || signed && digit(i + 2),
        _ => return false,
    };
    follows && !hex && i > 0 && (digit(i - 1) || s[i - 1] == '.')
}

/// What may stand in the field: digits, operators, the words the buttons write and, for programmers, hex literals.
pub fn clean(s: &str, programmer: bool) -> String {
    let mut out = String::new();
    let mut run = String::new();
    let flush = |run: &mut String, out: &mut String| {
        let mut rest = run.as_str();
        while !rest.is_empty() {
            let word = FUNCS.iter().chain(&WORDS).chain(&["mod"]).find(|w| rest.starts_with(**w));
            let first = rest.chars().next().unwrap();
            if let Some(w) = word {
                out.push_str(w);
                rest = &rest[w.len()..];
                continue;
            }
            if programmer && "abcdefxoABCDEF".contains(first) {
                out.push(first.to_ascii_lowercase());
            }
            rest = &rest[first.len_utf8()..];
        }
        run.clear();
    };
    let chars: Vec<_> = s.chars().map(math_width).collect();
    let mut hex = false;
    for (i, &c) in chars.iter().enumerate() {
        if !c.is_ascii_hexdigit() { hex = c == 'x' && i > 0 && chars[i - 1] == '0'; }
        if exponent(&chars, i, hex) {
            flush(&mut run, &mut out);
            out.push('E');
            continue;
        }
        if c.is_ascii_alphabetic() {
            run.push(c);
            continue;
        }
        flush(&mut run, &mut out);
        if c.is_ascii_digit() || " .,+-*/^%()!&|~<>√×÷−π".contains(c) {
            out.push(c);
        }
    }
    flush(&mut run, &mut out);
    out
}

/// 15 significant digits, so 0.1+0.2 reads as 0.3. The output parses back with `eval`.
pub fn show(v: f64) -> String {
    let r: f64 = format!("{v:.14e}").parse().unwrap_or(v);
    if r != 0.0 && !(1e-9..1e15).contains(&r.abs()) {
        let s = format!("{r:e}");
        let (m, e) = s.split_once('e').unwrap();
        format!("({m}*10^{e})")
    } else {
        format!("{}", r + 0.0)
    }
}

/// The result in the four bases; empty for fractions.
fn bases(v: f64) -> String {
    int(v).map_or(String::new(), |i| format!("HEX  {i:X}\r\nDEC  {i}\r\nOCT  {i:o}\r\nBIN  {i:b}"))
}

/// (category, units as (name, size in the base unit)). Temperature is handled apart.
type Units = &'static [(&'static str, f64)];
fn categories() -> [(&'static str, Units); 6] {
    [
        (t!("Длина", "Length", tw: "長度", ar: "الطول", uk: "Довжина", pl: "Długość"), &[("mm", 0.001), ("cm", 0.01), ("m", 1.0), ("km", 1000.0), ("in", 0.0254), ("ft", 0.3048), ("yd", 0.9144), ("mi", 1609.344)]),
        (t!("Масса", "Mass", tw: "質量", ar: "الكتلة", uk: "Маса", pl: "Masa"), &[("g", 0.001), ("kg", 1.0), ("t", 1000.0), ("oz", 0.028349523125), ("lb", 0.45359237)]),
        (t!("Данные", "Data", tw: "資料", ar: "البيانات", uk: "Дані", pl: "Dane"), &[("bit", 0.125), ("B", 1.0), ("KB", 1024.0), ("MB", 1048576.0), ("GB", 1073741824.0), ("TB", 1099511627776.0)]),
        (t!("Скорость", "Speed", tw: "速度", uk: "Швидкість", ar: "السرعة"), &[("m/s", 1.0), ("km/h", 1.0 / 3.6), ("mph", 0.44704), ("knot", 0.514444)]),
        (t!("Площадь", "Area", tw: "面積", ar: "المساحة", uk: "Площа", pl: "Powierzchnia"), &[("cm²", 0.0001), ("m²", 1.0), ("ha", 10000.0), ("km²", 1e6), ("ft²", 0.09290304), ("acre", 4046.8564224)]),
        (t!("Температура", "Temperature", tw: "溫度", ar: "درجة الحرارة", uk: "Температура", pl: "Temperatura"), &[("°C", 0.0), ("°F", 1.0), ("K", 2.0)]),
    ]
}

pub fn convert(category: usize, v: f64, from: usize, to: usize) -> f64 {
    let units = categories()[category].1;
    if category == 5 {
        let c = match from {
            0 => v,
            1 => (v - 32.0) / 1.8,
            _ => v - 273.15,
        };
        return match to {
            0 => c,
            1 => c * 1.8 + 32.0,
            _ => c + 273.15,
        };
    }
    v * units[from].1 / units[to].1
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Standard,
    Scientific,
    Programmer,
    Converter,
}

const BASE: [&str; 24] = ["(", ")", "%", "C", "sqrt", "^", "⌫", "/", "7", "8", "9", "*", "4", "5", "6", "-", "1", "2", "3", "+", "±", "0", ".", "="];
const SCI: [&str; 12] = ["sin", "cos", "tan", "asin", "acos", "atan", "ln", "log", "exp", "π", "e", "!"];
const PROG: [&str; 12] = ["A", "B", "C ", "D", "E", "F", "and", "or", "xor", "~", "<<", ">>"];
const MEMORY: [&str; 4] = ["MC", "MR", "M+", "M−"];
// control ids
const FIELD: usize = 1;
const HISTORY: usize = 2;
const BASES: usize = 3;
const CAT: usize = 4;
const FROM: usize = 5;
const TO: usize = 6;
const RESULT: usize = 7;
const KEY0: usize = 100; // BASE, then MEMORY
const EXTRA0: usize = 200; // SCI or PROG

thread_local! {
    static MODE: Cell<Mode> = const { Cell::new(Mode::Standard) };
    static STORED: Cell<f64> = const { Cell::new(0.0) };
    static MAIN_H: Cell<isize> = const { Cell::new(0) };
    static LINES: RefCell<Vec<(String,String)>> = const { RefCell::new(Vec::new()) }; // oldest first
    static LAST: RefCell<String> = const { RefCell::new(String::new()) };
}

fn item(id: usize) -> HWND {
    unsafe { GetDlgItem(MAIN_H.get() as HWND, id as i32) }
}

fn put(s: &str) {
    let f = item(FIELD);
    set_text(f, s);
    let n = s.encode_utf16().count();
    send(f, EM_SETSEL, n, n as isize);
}

fn equals(h: HWND) {
    let s = text(item(FIELD));
    if s.is_empty() {
        return;
    }
    match eval(&s) {
        Some(v) => {
            let r = show(v);
            if r != s {
                let line = format!("{s} = {r}");
                LINES.with_borrow_mut(|l| l.push((s.clone(), r.clone())));
                // LBS_HASSTRINGS exposes the unabridged expression and result to assistive technology.
                if send(item(HISTORY), LB_INSERTSTRING, 0, w(&line).as_ptr() as isize) < 0 {
                    LINES.with_borrow_mut(|l| { l.pop(); });
                } else {
                    send(item(HISTORY), LB_SETTOPINDEX, 0, 0);
                    if MODE.get() != Mode::Converter { unsafe { ShowWindow(item(HISTORY), SW_SHOW); } }
                }
            }
            put(&r);
            LAST.with_borrow_mut(|v| *v = format!("{s} ="));
            unsafe { windows_sys::Win32::Graphics::Gdi::InvalidateRect(h, std::ptr::null(), 0); }
        }
        None => info(h, t!("Не получается посчитать", "Cannot calculate that", tw: "無法計算此算式", ar: "تعذّر حساب ذلك", uk: "Не вдається обчислити", pl: "Nie można tego obliczyć")),
    }
}

fn update() {
    // In the keypad modes there is no live result view. Evaluating the entire
    // expression on each edit (and again on Enter) just stalls the input thread.
    let mode = MODE.get();
    if matches!(mode, Mode::Standard | Mode::Scientific) { return; }
    let v = eval(&text(item(FIELD)));
    if mode == Mode::Programmer {
        set_text(item(BASES), &v.map_or(String::new(), bases));
    }
    if mode == Mode::Converter {
        let sel = |id| send(item(id), CB_GETCURSEL, 0, 0).max(0) as usize;
        let out = v.map_or(String::new(), |v| show(convert(sel(CAT), v, sel(FROM), sel(TO))));
        set_text(item(RESULT), &out);
    }
}

fn fill_units() {
    let c = send(item(CAT), CB_GETCURSEL, 0, 0).max(0) as usize;
    for (id, first) in [(FROM, 0), (TO, 1)] {
        send(item(id), CB_RESETCONTENT, 0, 0);
        for (name, _) in categories()[c].1 {
            send(item(id), CB_ADDSTRING, 0, w(name).as_ptr() as isize);
        }
        send(item(id), CB_SETCURSEL, first, 0);
    }
}

fn set_mode(h: HWND, mode: Mode) {
    MODE.set(mode);
    let visible = |id: usize, on: bool| unsafe { ShowWindow(item(id), if on { SW_SHOW } else { SW_HIDE }) };
    let keys = mode != Mode::Converter;
    for i in 0..BASE.len() + MEMORY.len() {
        visible(KEY0 + i, keys);
    }
    let labels: &[&str] = if mode == Mode::Programmer { &PROG } else { &SCI };
    let advanced = matches!(mode, Mode::Scientific | Mode::Programmer);
    if advanced || !item(EXTRA0).is_null() {
        for (i, label) in labels.iter().enumerate() {
            let id = EXTRA0 + i;
            let key = item(id);
            if key.is_null() && advanced {
                let btn = ctl(h, "BUTTON", view::key_label(label), WS_TABSTOP | BS_OWNERDRAW as u32, 0, id);
                view::watch_hover(btn);
            } else if !key.is_null() {
                if advanced { set_text(key, view::key_label(label)); }
                visible(id, advanced);
            }
        }
    }
    visible(HISTORY, keys && LINES.with_borrow(|l| !l.is_empty()));
    set_text(item(view::MODE_PICKER), view::mode_name(mode));
    visible(BASES, mode == Mode::Programmer);
    for id in [CAT, FROM, TO, RESULT] {
        visible(id, !keys);
    }
    let (width, height) = match mode {
        Mode::Standard => (688, 568),
        Mode::Scientific => (790, 610),
        Mode::Programmer => (810, 674),
        Mode::Converter => (470, 327),
    };
    unsafe {
        SetWindowPos(h, std::ptr::null_mut(), 0, 0, px(width), px(height), SWP_NOMOVE | SWP_NOZORDER);
        send(h, WM_SIZE, 0, 0);
        windows_sys::Win32::Graphics::Gdi::InvalidateRect(h, std::ptr::null(), 1);
    }
    update();
}

fn recall() {
    let sel = send(item(HISTORY), LB_GETCURSEL, 0, 0);
    if sel < 0 { return; }
    let result = LINES.with_borrow(|l| l.len().checked_sub(sel as usize+1).and_then(|i| l.get(i)).cloned());
    if let Some((expression,result))=result {
        put(&result);
        LAST.with_borrow_mut(|v| *v=format!("{expression} ="));
        unsafe { SetFocus(item(FIELD)); windows_sys::Win32::Graphics::Gdi::InvalidateRect(MAIN_H.get() as HWND,std::ptr::null(),0); }
    }
}

fn press(h: HWND, key: &str) {
    let s = text(item(FIELD));
    match key {
        "C" => put(""),
        "=" => equals(h),
        "⌫" => put(&s.chars().take(s.chars().count().saturating_sub(1)).collect::<String>()),
        "±" => put(&s.strip_prefix("-(").and_then(|r| r.strip_suffix(')')).map_or_else(|| format!("-({s})"), str::to_string)),
        "MC" => STORED.set(0.0),
        "MR" => put(&format!("{s}{}", show(STORED.get()))),
        "M+" | "M−" => {
            if let Some(v) = eval(&s) {
                STORED.set(STORED.get() + if key == "M+" { v } else { -v });
            }
        }
        k if FUNCS.contains(&k) || k == "exp" => put(&format!("{s}{k}(")),
        "A" | "B" | "C " | "D" | "E" | "F" => {
            // a hex digit starts a 0x literal when none is open
            let open = s.rfind("0x").is_some_and(|i| s[i + 2..].chars().all(|c| c.is_ascii_hexdigit()));
            put(&format!("{s}{}{}", if open { "" } else { "0x" }, key.trim().to_lowercase()));
        }
        k => put(&format!("{s}{k}")),
    }
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_CREATE => {
            MAIN_H.set(h as isize);
            LAST.with_borrow_mut(String::clear);
            LINES.with_borrow_mut(Vec::clear);
            let e = ctl(h, "EDIT", "", WS_TABSTOP | (ES_RIGHT | ES_AUTOHSCROLL) as u32, 0, FIELD);
            ctl(h, "LISTBOX", crate::utility_labels::history(), WS_TABSTOP |
                (LBS_NOTIFY | LBS_NOINTEGRALHEIGHT | LBS_OWNERDRAWFIXED | LBS_HASSTRINGS) as u32, 0, HISTORY);
            let b = ctl(h, "EDIT", "", (ES_MULTILINE | ES_READONLY) as u32, 0, BASES);
            send(b, WM_SETFONT, font("Consolas", 11) as usize, 1);
            for (i, k) in BASE.iter().chain(&MEMORY).enumerate() {
                ctl(h, "BUTTON", view::key_label(k), WS_TABSTOP | BS_OWNERDRAW as u32, 0, KEY0 + i);
            }
            let cat = ctl(h, "COMBOBOX", "", WS_TABSTOP | CBS_DROPDOWNLIST as u32, 0, CAT);
            for (name, _) in categories() {
                send(cat, CB_ADDSTRING, 0, w(name).as_ptr() as isize);
            }
            send(cat, CB_SETCURSEL, 0, 0);
            for id in [FROM, TO] {
                ctl(h, "COMBOBOX", "", WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32, 0, id);
            }
            let r = ctl(h, "EDIT", "", (ES_RIGHT | ES_READONLY) as u32, 0, RESULT);
            view::init_controls(h,e,r);
            crate::list_rail::install(item(HISTORY));
            fill_units();
        }
        WM_SIZE => view::layout(h),
        WM_PAINT => view::paint(h),
        WM_PRINTCLIENT => view::panel(h,wp as windows_sys::Win32::Graphics::Gdi::HDC),
        WM_DRAWITEM if lp != 0 && view::draw_item(unsafe{&*(lp as *const DRAWITEMSTRUCT)}) => return 1,
        WM_MEASUREITEM if lp != 0 && view::measure(unsafe{&mut *(lp as *mut MEASUREITEMSTRUCT)}) => return 1,
        WM_GETMINMAXINFO if lp!=0 => {
            let limits=unsafe{&mut*(lp as *mut MINMAXINFO)};
            limits.ptMinTrackSize=POINT{x:px(350),y:px(match MODE.get(){Mode::Converter=>315,Mode::Programmer=>523,_=>456})};
        }
        WM_SETFOCUS => {
            unsafe { SetFocus(item(FIELD)) };
        }
        WM_COMMAND => {
            let (id, code) = (wp & 0xffff, (wp >> 16) as u32);
            match id {
                FIELD if code == EN_CHANGE => {
                    let changed=LAST.with_borrow_mut(|v| {let had=!v.is_empty();v.clear();had});
                    if changed {unsafe{windows_sys::Win32::Graphics::Gdi::InvalidateRect(h,std::ptr::null(),0);}}
                    // typed or pasted letters vanish, the caret stays where it was
                    let s = text(item(FIELD));
                    let good = clean(&s, MODE.get() == Mode::Programmer);
                    if good != s {
                        let mut end = 0u32;
                        send(item(FIELD), EM_GETSEL, 0, &mut end as *mut u32 as isize);
                        let at = (end as usize).saturating_sub(s.encode_utf16().count().saturating_sub(good.encode_utf16().count()));
                        set_text(item(FIELD), &good);
                        send(item(FIELD), EM_SETSEL, at, at as isize);
                    }
                    update();
                }
                CAT if code == CBN_SELCHANGE => {
                    fill_units();
                    update();
                }
                FROM | TO if code == CBN_SELCHANGE => update(),
                HISTORY if code == LBN_DBLCLK => recall(),
                8 => {
                    let focus=unsafe{GetFocus()};
                    let id=unsafe{GetDlgCtrlID(focus)};
                    if MODE.get()==Mode::Converter && [CAT,FROM,TO].contains(&(id as usize)) && send(focus,CB_GETDROPPEDSTATE,0,0)!=0 {
                        send(focus,WM_KEYDOWN,VK_RETURN as usize,0);
                    } else if focus==item(HISTORY){recall()}
                    else if id==view::MODE_PICKER as i32 || (KEY0 as i32..(KEY0+BASE.len()+MEMORY.len())as i32).contains(&id) ||
                        (EXTRA0 as i32..(EXTRA0+12)as i32).contains(&id) {send(focus,BM_CLICK,0,0);}
                    else {equals(h)}
                }
                15 => unsafe{
                    let next=GetNextDlgTabItem(h,GetFocus(),i32::from(GetKeyState(VK_SHIFT as i32)<0));
                    if !next.is_null(){SetFocus(next);}
                },
                view::MODE_PICKER if code==BN_CLICKED => view::show_mode_menu(h),
                9 => {
                    let focus=unsafe{GetFocus()};
                    if MODE.get()==Mode::Converter && [CAT,FROM,TO].contains(&(unsafe{GetDlgCtrlID(focus)} as usize)) && send(focus,CB_GETDROPPEDSTATE,0,0)!=0 {
                        send(focus,WM_KEYDOWN,VK_ESCAPE as usize,0);
                    }else{put("")}
                }
                10 => set_mode(h, Mode::Standard),
                11 => set_mode(h, Mode::Scientific),
                12 => set_mode(h, Mode::Programmer),
                13 => set_mode(h, Mode::Converter),
                i if ((KEY0..KEY0+BASE.len()+MEMORY.len()).contains(&i) || (EXTRA0..EXTRA0+12).contains(&i)) && code == BN_CLICKED => {
                    let key = if i >= EXTRA0 {
                        if MODE.get() == Mode::Programmer { PROG[i - EXTRA0] } else { SCI[i - EXTRA0] }
                    } else {
                        BASE.iter().chain(&MEMORY).nth(i - KEY0).copied().unwrap_or("")
                    };
                    press(h, key);
                    unsafe { SetFocus(item(FIELD)) };
                    let n = text(item(FIELD)).encode_utf16().count();
                    send(item(FIELD), EM_SETSEL, n, n as isize);
                }
                _ => {}
            }
        }
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        _ => return unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
    0
}

pub fn run() {
    let h = window("wintools-calc", crate::utility_labels::calculator(), 688, 568, proc, MAIN, 0);
    set_mode(h, Mode::Standard);
    let ctrl = |k: u8, id| (true, k as u16, id);
    crate::gui::run(h, &[(false, VK_RETURN, 8), (false, VK_ESCAPE, 9), (false, VK_TAB, 15), ctrl(b'1', 10), ctrl(b'2', 11), ctrl(b'3', 12), ctrl(b'4', 13)]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scientific_literals_round_trip_through_the_field_without_changing_hex_or_euler() {
        for (input, want) in [("1.5E+10",15_000_000_000.0),("4e-3",0.004),("２Ｅ＋３",2000.0),("2E3+1",2001.0)] {
            assert_eq!(eval(&clean(input, false)), Some(want));
        }
        assert_eq!(clean("1.5E-", false), "1.5E-");
        assert_eq!(eval("1.5E-"), None);
        assert_eq!(eval("1E999"), None);
        assert_eq!(eval(&clean("0x1E5+1", true)), Some(486.0));
        assert_eq!(eval("e+1"), Some(std::f64::consts::E + 1.0));
    }

    #[test]
    fn history_recalls_the_full_result_even_when_it_extends_the_display() {
        let h = window("elevenrust-calc-recall-test", "Calculator", 560, 500, proc, MAIN, 0);
        put("75*2");
        equals(h);
        put("3*5");
        equals(h);
        assert_eq!(text(item(FIELD)), "15");
        send(item(HISTORY), LB_SETCURSEL, 1, 0);
        recall();
        let actual = text(item(FIELD));
        unsafe { DestroyWindow(h); }
        assert_eq!(actual, "150");
    }

    /// Uses only an invisible calculator window, its own edit, buttons and history.
    #[test]
    #[ignore = "requires a Windows GUI session"]
    fn compact_window_keeps_keypad_and_history_functional() {
        let h = window("elevenrust-calc-layout-test", "Calculator", 600, 500, proc, MAIN, 0);
        set_mode(h, Mode::Standard);
        assert!(item(EXTRA0).is_null());
        set_mode(h, Mode::Scientific);
        let first = item(EXTRA0);
        assert!(!first.is_null());
        assert_eq!(text(first), view::key_label(SCI[0]));
        set_mode(h, Mode::Programmer);
        assert_eq!(item(EXTRA0), first);
        assert_eq!(text(first), view::key_label(PROG[0]));
        set_mode(h, Mode::Scientific);
        crate::theme::attach(h);
        let (width,height)=crate::theme::fixture::dimensions(400,500);
        unsafe {SetWindowPos(h,std::ptr::null_mut(),0,0,px(width),px(height), SWP_NOMOVE|SWP_NOZORDER|SWP_NOACTIVATE);}
        let bounds = |hwnd| unsafe { let mut r:RECT = std::mem::zeroed(); assert_ne!(GetWindowRect(hwnd,&mut r),0);r };
        let grid = bounds(item(KEY0+23));
        assert!(grid.right-grid.left >= px(36));
        assert!(grid.bottom-grid.top >= px(18), "digits should remain usable");
        let style=|| unsafe {GetWindowLongW(item(HISTORY),GWL_STYLE) as u32};
        assert_eq!(style()&WS_VISIBLE,0,"empty ledger uses its text placeholder");
        for (s,val) in [("125*8","1000"),("144/12","12"),("2+3*4","14")] {
            put(s);
            send(item(KEY0+23),BM_CLICK,0,0);
            assert_eq!(text(item(FIELD)),val);
        }
        let history=bounds(item(HISTORY));
        assert!(history.top>=grid.bottom || history.left>=grid.right);
        assert_ne!(style()&WS_VISIBLE,0);
        assert_ne!(style() & LBS_HASSTRINGS as u32,0);
        assert_eq!(style() & (WS_VSCROLL | WS_HSCROLL),0);
        if width<=500 {
            let (w,hist_h)=client(item(HISTORY));
            let list=item(HISTORY);
            let at=|y:i32| ((y as isize)<<16)|(w-2)as isize;
            send(list,WM_LBUTTONDOWN,1,at(hist_h-1));
            send(list,WM_LBUTTONUP,0,at(hist_h-1));
            assert!(send(list,LB_GETTOPINDEX,0,0)>0,"rail page click scrolls");
            send(list,WM_VSCROLL,SB_TOP as usize,0);
            send(list,WM_LBUTTONDOWN,1,at(px(6)));
            assert_eq!(unsafe{GetCapture()},list);
            send(list,WM_MOUSEMOVE,1,at(hist_h+px(20)));
            send(list,WM_LBUTTONUP,0,at(hist_h+px(20)));
            assert!(send(list,LB_GETTOPINDEX,0,0)>0,"thumb drag beyond client reaches end");
            assert_ne!(unsafe{GetCapture()},list);
            send(list,WM_VSCROLL,SB_TOP as usize,0);
            send(list,WM_KEYDOWN,VK_END as usize,0);
            assert_eq!(send(list,LB_GETCURSEL,0,0),2);
            send(list,WM_KEYDOWN,VK_HOME as usize,0);
            assert_eq!(send(list,LB_GETCURSEL,0,0),0);
            let mut lines=3u32;
            unsafe{SystemParametersInfoW(SPI_GETWHEELSCROLLLINES,0,(&mut lines as *mut u32).cast(),0);}
            send(list,WM_MOUSEWHEEL,(-120i16 as u16 as usize)<<16,0);
            if lines>0 {assert!(send(list,LB_GETTOPINDEX,0,0)>0,"mouse wheel scrolls");}
            send(list,WM_VSCROLL,SB_TOP as usize,0);
        }
        assert_eq!(send(item(HISTORY),LB_GETCOUNT,0,0),3);
        crate::theme::fixture::assert_modern_surface(h,&[item(HISTORY),item(FIELD)]);
        // Recall must distinguish the second row from the first, and an absent selection is a no-op.
        send(item(HISTORY),LB_SETCURSEL,1,0);
        send(h,WM_COMMAND,HISTORY|((LBN_DBLCLK as usize)<<16),item(HISTORY) as isize);
        assert_eq!(text(item(FIELD)),"12");
        send(item(HISTORY),LB_SETCURSEL,usize::MAX,0);
        recall();
        assert_eq!(text(item(FIELD)),"12");
        send(item(HISTORY),LB_SETCURSEL,0,0);
        unsafe{SetFocus(item(HISTORY));}
        assert_eq!(unsafe{GetFocus()},item(HISTORY));
        send(h,WM_COMMAND,8,0); // Same dispatch as the native Enter accelerator.
        assert_eq!(text(item(FIELD)),"14");
        if width <= 500 {
            set_mode(h,Mode::Standard);
            unsafe {SetWindowPos(h,std::ptr::null_mut(),0,0,px(width),px(height),SWP_NOMOVE|SWP_NOZORDER|SWP_NOACTIVATE);}
            assert_eq!(send(item(HISTORY),LB_GETCOUNT,0,0),3);
            assert_eq!(text(item(FIELD)),"14");
        }
        crate::theme::fixture::capture(h, |cx,cy,pixels| {
            let bg=&pixels[0..3];
            let ink=pixels.chunks_exact(4).filter(|p| p[..3]!=*bg).count();
            assert!(ink>(cx*cy/20) as usize, "calculator controls must paint");
            println!("rendered {cx}x{cy}; non-canvas pixels: {ink}");
        });
        unsafe { DestroyWindow(h); }
    }

    #[test]
    fn letters_are_dropped() {
        assert_eq!(clean("2+аб3qz*(4,5)", false), "2+3*(4,5)");
        assert_eq!(clean("sqrt(9)z", false), "sqrt(9)");
        assert_eq!(clean("sin(90)+0xFF", true), "sin(90)+0xff");
        assert_eq!(clean("0xff", false), "0");
    }

    #[test]
    fn fullwidth_math_keeps_pasted_numbers_and_operators() {
        for (text, normalized, result) in [
            ("1＋2", "1+2", 3.0), ("１+2", "1+2", 3.0), ("（１．５＋２．５）＊２", "(1.5+2.5)*2", 8.0),
            ("１。５＋２", "1.5+2", 3.5), ("１，５×２", "1,5×2", 3.0), ("３！", "3!", 6.0),
            ("２＜＜１", "2<<1", 4.0), ("２｜１", "2|1", 3.0), ("６＆３", "6&3", 2.0),
        ] {
            assert_eq!(clean(text, true), normalized);
            assert_eq!(eval(text), Some(result));
            assert_eq!(eval(&clean(text, true)), Some(result));
        }
    }

    #[test]
    fn mod_preserves_real_remainders_but_not_decimal_roundoff() {
        for (text, result) in [
            ("1 mod 0.1", "0"), ("-1 mod 0.1", "0"), ("1 mod -0.1", "0"),
            ("(0.1+0.2) mod 0.1", "0"), ("0.3 mod 0.1", "0"), ("100 mod 0.01", "0"),
            ("1 mod 0.3", "0.1"), ("-5.5 mod 2", "-1.5"), ("0.05 mod 0.1", "0.05"),
            ("1.0009765625 mod 1", "0.0009765625"), ("4503599627370497 mod 65536", "1"),
        ] {
            assert_eq!(eval(text).map(show).as_deref(), Some(result), "{text}");
        }
        assert_eq!(eval("1.5 mod 0"), None);
    }

    #[test]
    fn evaluates_with_precedence() {
        for (s, v) in [("1+2*3", "7"), ("0,1+0,2", "0.3"), ("-2^2", "-4"), ("2^3^2", "512"), ("sqrt(16)/2", "2"), ("50%*200", "100"), ("(1+2)×3", "9"),
            ("sin(180)", "0"), ("cos(60)", "0.5"), ("log(1000)", "3"), ("5!", "120"), ("0xff and 0x0f", "15"), ("1<<4|1", "17"), ("6 xor 3", "5"), ("7 mod 4", "3"), ("~0", "-1")] {
            assert_eq!(eval(s).map(show).as_deref(), Some(v), "{s}");
        }
        for s in ["", "1/0", "1+", "(1", "abc", "tan(90)", "1.5 and 1", "1<<99", "200!", &"(".repeat(10_000), &"√".repeat(999)] {
            assert_eq!(eval(s), None, "{s}");
        }
        let big = eval("2^70").unwrap();
        assert!((eval(&show(big)).unwrap() / big - 1.0).abs() < 1e-9);
        assert_eq!(show(convert(5, 100.0, 0, 1)), "212");
        assert_eq!(show(convert(0, 1.0, 3, 2)), "1000");
    }
}
