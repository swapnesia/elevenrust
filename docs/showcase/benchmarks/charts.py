from pathlib import Path
import json
from statistics import median
from xml.sax.saxutils import escape

folder = Path(__file__).resolve().parent
data = json.loads((folder / "timings.json").read_text())
shell = json.loads((folder / "start.json").read_text())
colors = {"ElevenRust":"#60e2ce", "WinRust":"#b6a6ff", "Previous":"#9fb5c2", "Windows":"#76bdff"}
labels = ["Preview", "WinRust 0.8.9", "ElevenRust 0.8.24", "Windows 11"]

def chart(file, title, unit, rows):
    height = 161 + len(rows)*96
    svg = [f'<svg xmlns="http://www.w3.org/2000/svg" width="1040" height="{height}" viewBox="0 0 1040 {height}" font-family="Segoe UI,Arial,sans-serif"><title>{title} in {unit}</title><rect width="1040" height="{height}" rx="18" fill="#10252c"/>']
    def text(x,y,value,size=19,color="#f4ffff",weight=400,anchor="start"):
        svg.append(f'<text x="{x}" y="{y}" font-size="{size}" fill="{color}" font-weight="{weight}" text-anchor="{anchor}">{escape(value)}</text>')
    text(32,46,title,30,weight=650)
    text(1006,45,f"Median · {unit} · Lower is better",20,"#c8dadf",anchor="end")
    for x, name, label in zip([34,180,376,622],colors,labels):
        if any(name in series for series in rows.values()):
            svg.append(f'<circle cx="{x+5}" cy="85" r="6" fill="{colors[name]}"/>')
            text(x+21,92,label,19,colors[name],600)
    text(1006,92,"Preview vs WinRust",18,"#c8dadf",anchor="end")
    for i,(key,series) in enumerate(rows.items()):
        y=113+96*i
        svg.append(f'<path d="M32 {y}H1008" stroke="#32515a"/>')
        text(32,y+55,key,21,weight=600)
        for j,name in enumerate(n for n in colors if n in series):
            cy=y+48+(j-(len(series)-1)/2)*26
            width=425*series[name]/max(series.values())
            svg.append(f'<rect x="224" y="{cy-6}" width="{width:.2f}" height="12" rx="6" fill="{colors[name]}"/>')
            text(813,cy+6,f"{series[name]:.2f} {unit}",18,colors[name],600,"end")
        diff=100*(series["ElevenRust"]/series["WinRust"]-1)
        text(1006,y+56,f"{diff:+.1f}%",25,"#ffbf95" if diff>0 else colors["ElevenRust"],600,"end")
        print(key,{n:round(v,2) for n,v in series.items()},round(diff,1))
    text(32,height-17,"Each row has its own scale. Negative values mean less " + ("memory." if unit=="MiB" else "time."),17,"#bfd5d9")
    (folder/(file+".svg")).write_text("\n".join(svg+["</svg>",""]),"utf8",newline="\n")

for index, title, unit, file in [(0,"Time to a responsive window","ms","launch"),(1,"Private RAM after one second","MiB","memory")]:
    assert all(len(v)==7 for row in data.values() for v in row.values())
    rows={k:{n:median(x[index] for x in v)/(1048576 if index else 1) for n,v in row.items()} for k,row in data.items()}
    chart(file,title,unit,rows)

assert all([len(v) for v in series]==[7,51,51] for series in shell.values())
chart("shell","Time to repaint one frame","ms",{
    label:{n:median(series[index])/1e6 for n,series in shell.items()}
    for label,index in [("Taskbar",1),("Start menu",2)]
})
