//! Routing for the setup window and its installed-version handoff.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Startup { Normal, Resumed, Refused, Cli }

pub(crate) fn startup(args: &[String], resume: &str, valid: impl FnOnce() -> bool) -> Startup {
    if args.is_empty() { return Startup::Normal; }
    if args.iter().any(|arg| arg == resume) {
        return if args.len() == 1 && valid() { Startup::Resumed } else { Startup::Refused };
    }
    Startup::Cli
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Handoff { None, Offer, Automatic }

pub(crate) fn handoff(newer: bool, work_open: bool, tried: bool) -> Handoff {
    if !newer { Handoff::None }
    else if work_open || tried { Handoff::Offer }
    else { Handoff::Automatic }
}

#[cfg(test)]
mod tests {
    use super::*;
    const RESUME: &str = "--resume-installed-update";

    #[test]
    fn normal_and_cli_launches_keep_their_own_path() {
        assert_eq!(startup(&[], RESUME, || panic!("normal open does not need verification")), Startup::Normal);
        assert_eq!(startup(&["list".into()], RESUME, || panic!("CLI is independent")), Startup::Cli);
    }

    #[test]
    fn installed_resume_accepts_one_exact_flag_only_after_validation() {
        assert_eq!(startup(&[RESUME.into()], RESUME, || true), Startup::Resumed);
        assert_eq!(startup(&[RESUME.into()], RESUME, || false), Startup::Refused);
        assert_eq!(startup(&[RESUME.into(), "untrusted state".into()], RESUME, || panic!("bad arguments")), Startup::Refused);
        assert_eq!(startup(&["list".into(), RESUME.into()], RESUME, || panic!("bad arguments")), Startup::Refused);
    }

    #[test]
    fn already_running_current_edition_never_reopens_itself() {
        for work in [false,true] {
            for tried in [false,true] {
                assert_eq!(handoff(false, work, tried), Handoff::None);
            }
        }
    }

    #[test]
    fn new_installed_version_opens_once_only_when_the_wizard_is_idle() {
        assert_eq!(handoff(true, false, false), Handoff::Automatic);
        assert_eq!(handoff(true, true, false), Handoff::Offer);
        assert_eq!(handoff(true, false, true), Handoff::Offer);
    }
}
