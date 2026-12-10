use super::catalog::Game;
use super::observe::{Alert, End, LoadError, Look, Observation};
use serde::{Deserialize, Serialize};

const NETWORK_WORDS: &[&str] = &[
    "internet",
    "network",
    "connection",
    "connect to",
    "connecting",
    "server",
    "offline",
    "wi-fi",
    "wifi",
    "timed out",
    "unreachable",
    "unable to reach",
    "update required",
    "new version",
    "please update",
    "must update",
    "latest version",
];

const NOT_NETWORK: &[&str] = &["game center"];

const FEW_MISSING: usize = 3;

pub fn network_alert(alerts: &[Alert]) -> Option<String> {
    alerts.iter().find_map(|a| {
        let text = format!("{} {}", a.title, a.message).to_lowercase();
        let online = NETWORK_WORDS.iter().any(|w| text.contains(w)) && !NOT_NETWORK.iter().any(|w| text.contains(w));
        online.then(|| if a.message.is_empty() { a.title.clone() } else { format!("{}: {}", a.title, a.message) })
    })
}

fn names(list: &[String], shown: usize) -> String {
    let mut out = list.iter().take(shown).cloned().collect::<Vec<_>>().join(", ");
    if list.len() > shown {
        out.push_str(&format!(" and {} more", list.len() - shown));
    }
    out
}

fn all_blank(o: &Observation) -> Option<Look> {
    let looks: Vec<Look> = o.shots.iter().filter_map(|s| s.look).collect();
    if looks.iter().any(|l| !l.blank()) {
        return None;
    }
    Some(looks.last().copied().unwrap_or(Look::Black))
}

pub fn auto_score(o: &Observation) -> (u8, String) {
    let (score, status) = screen_score(o);
    let n = o.called.len();
    if score == 0 || n == 0 {
        return (score, status);
    }
    let penalty = if n <= FEW_MISSING { 1 } else { 2 };
    (score.saturating_sub(penalty).max(1), format!("{status}, {n} not implemented"))
}

fn screen_score(o: &Observation) -> (u8, String) {
    if let Some(e) = &o.load_error {
        let status = match e {
            LoadError::Encrypted => "Encrypted (FairPlay)".to_string(),
            LoadError::Arm64Only => "64-bit only".to_string(),
            LoadError::Cpu(c) => format!("Unsupported CPU ({c})"),
            LoadError::Missing(v) => format!("Missing: {}", names(v, 3)),
            LoadError::Failed(r) => format!("Does not load: {r}"),
        };
        return (0, status);
    }
    match &o.end {
        End::Crashed { reason, .. } if o.frames == 0 => return (0, format!("Crashes at start: {reason}")),
        End::Exited { .. } if o.frames == 0 => return (0, "Quits at start".into()),
        End::Survived if o.frames == 0 => return (0, format!("Draws nothing in {:.0} s", o.run_s)),
        End::Crashed { reason, .. } => return (1, format!("Stops: {reason}")),
        End::Exited { .. } => return (1, "Stops: the game quits by itself".into()),
        End::Survived => {}
    }
    if network_alert(&o.open_alerts).is_some() {
        return (1, "Needs its online service".into());
    }
    if let Some(l) = all_blank(o) {
        let status = match l {
            Look::White => "White screen",
            Look::Uniform => "Blank screen",
            _ => "Black screen",
        };
        return (2, status.into());
    }
    if o.shots.last().is_some_and(|s| s.look.is_none()) {
        return (2, "Freezes after its first screens".into());
    }
    if o.shots.last().and_then(|s| s.look).is_some_and(|l| l.blank()) {
        return (2, "Ends on a blank screen".into());
    }
    if !o.changing {
        return (2, "Stays on its first screen".into());
    }
    (3, "Reaches its title or menus".into())
}

pub fn shortfall(previous: u8, o: &Observation) -> Option<String> {
    if previous == 0 {
        return None;
    }
    let (auto, status) = auto_score(o);
    if previous == 1 {
        return (auto == 0).then_some(status);
    }
    let stopped = !matches!(o.end, End::Survived);
    (auto == 0 || stopped || all_blank(o).is_some()).then_some(status)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Regression {
    pub previous_score: u8,
    pub previous_status: String,
    pub observed: String,
    pub accepted: bool,
}

pub fn decide(mut g: Game, existing: bool, edited: bool, o: &Observation, accept: bool) -> (Game, Option<Regression>) {
    let (auto, status) = auto_score(o);
    g.set_missing(&o.missing);
    if !existing {
        g.score = auto;
        g.status = status;
        g.verified = false;
        return (g, None);
    }
    if edited {
        g.verified = true;
    }
    if let Some(observed) = shortfall(g.score, o).filter(|_| g.verified || auto < g.score) {
        let r = Regression { previous_score: g.score, previous_status: g.status.clone(), observed, accepted: accept };
        if accept {
            g.score = auto;
            g.status = status;
            g.verified = false;
        }
        return (g, Some(r));
    }
    if g.verified {
        if g.score == 10 && g.missing_count() > 0 {
            g.score = 9;
        }
    } else {
        g.score = auto;
        g.status = status;
    }
    (g, None)
}

pub fn decide_predicted(mut g: Game, existing: bool, edited: bool, predicted: (u8, String), missing: &[String]) -> Game {
    g.set_missing(missing);
    if existing && (edited || g.verified) {
        g.verified = true;
        if g.score == 10 && g.missing_count() > 0 {
            g.score = 9;
        }
        return g;
    }
    g.score = predicted.0;
    g.status = predicted.1;
    g.verified = false;
    g
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn predictions_never_override_a_person() {
        let mut verified = Game::new("A", 10, "Perfect");
        verified.verified = true;
        let g = decide_predicted(verified, true, false, (2, "predicted".into()), &["_x".into()]);
        assert_eq!((g.score, g.status.as_str(), g.verified, g.missing.len()), (9, "Perfect", true, 1));
        let g = decide_predicted(Game::new("B", 6, "Edited"), true, true, (3, "predicted".into()), &[]);
        assert_eq!((g.score, g.verified), (6, true));
        let g = decide_predicted(Game::new("C", 2, "old"), true, false, (3, "predicted".into()), &[]);
        assert_eq!((g.score, g.status.as_str(), g.verified), (3, "predicted", false));
        let g = decide_predicted(Game::new("D", 0, ""), false, false, (1, "p".into()), &[]);
        assert_eq!(g.score, 1);
    }
    use crate::compat::observe::Shot;

    fn shot(look: Option<Look>) -> Shot {
        Shot { at_s: 1.0, file: look.map(|_| "x.png".into()), look }
    }

    fn running(shots: Vec<Shot>, changing: bool) -> Observation {
        Observation { frames: 900, run_s: 60.0, shots, changing, ..Observation::not_run(LoadError::Encrypted) }.loaded()
    }

    impl Observation {
        fn loaded(mut self) -> Observation {
            self.load_error = None;
            self
        }
    }

    fn menu() -> Observation {
        running(vec![shot(Some(Look::Black)), shot(Some(Look::Content)), shot(Some(Look::Content))], true)
    }

    #[test]
    fn scores_load_failures_as_zero() {
        assert_eq!(auto_score(&Observation::not_run(LoadError::Encrypted)), (0, "Encrypted (FairPlay)".into()));
        assert_eq!(auto_score(&Observation::not_run(LoadError::Arm64Only)), (0, "64-bit only".into()));
        let m = Observation::not_run(LoadError::Missing(vec!["A".into(), "B".into(), "C".into(), "D".into(), "E".into()]));
        assert_eq!(auto_score(&m), (0, "Missing: A, B, C and 2 more".into()));
        let crash = Observation { end: End::Crashed { reason: "umask() not implemented".into(), at_s: 1.0 }, frames: 0, ..menu() };
        assert_eq!(auto_score(&crash), (0, "Crashes at start: umask() not implemented".into()));
        let hang = Observation { frames: 0, shots: vec![], ..menu() };
        assert_eq!(auto_score(&hang), (0, "Draws nothing in 60 s".into()));
    }

    #[test]
    fn scores_stops_and_online_games_as_one() {
        let crash = Observation { end: End::Crashed { reason: "memory fault".into(), at_s: 20.0 }, ..menu() };
        assert_eq!(auto_score(&crash), (1, "Stops: memory fault".into()));
        let quit = Observation { end: End::Exited { code: 0, at_s: 20.0 }, ..menu() };
        assert_eq!(auto_score(&quit).0, 1);
        let online = Observation { open_alerts: vec![Alert { title: "Error".into(), message: "Cannot connect to the server.".into() }], ..menu() };
        assert_eq!(auto_score(&online), (1, "Needs its online service".into()));
        let gc = Observation { open_alerts: vec![Alert { title: "Game Center".into(), message: "Cannot connect to Game Center".into() }], ..menu() };
        assert_eq!(auto_score(&gc).0, 3);
        let rate = Observation { open_alerts: vec![Alert { title: "Rate us".into(), message: "Do you like this game?".into() }], ..menu() };
        assert_eq!(auto_score(&rate).0, 3);
    }

    #[test]
    fn scores_blank_static_and_changing_screens() {
        assert_eq!(auto_score(&running(vec![shot(Some(Look::Black)); 3], false)), (2, "Black screen".into()));
        assert_eq!(auto_score(&running(vec![shot(Some(Look::White)); 3], false)), (2, "White screen".into()));
        assert_eq!(auto_score(&running(vec![shot(None); 3], false)), (2, "Black screen".into()));
        assert_eq!(auto_score(&running(vec![shot(Some(Look::Content)); 3], false)), (2, "Stays on its first screen".into()));
        assert_eq!(auto_score(&running(vec![shot(Some(Look::Content)), shot(Some(Look::Content)), shot(None)], true)), (2, "Freezes after its first screens".into()));
        assert_eq!(auto_score(&running(vec![shot(Some(Look::Content)), shot(Some(Look::Black))], true)), (2, "Ends on a blank screen".into()));
        assert_eq!(auto_score(&menu()), (3, "Reaches its title or menus".into()));
    }

    #[test]
    fn lowers_scores_by_the_unimplemented_calls() {
        let called = |n: usize| Observation { called: (0..n).map(|i| format!("_f{i}")).collect(), ..menu() };
        assert_eq!(auto_score(&called(1)), (2, "Reaches its title or menus, 1 not implemented".into()));
        assert_eq!(auto_score(&called(3)).0, 2);
        assert_eq!(auto_score(&called(4)), (1, "Reaches its title or menus, 4 not implemented".into()));
        let blank = Observation { called: vec!["_f".into(); 9], ..running(vec![shot(Some(Look::Black)); 3], false) };
        assert_eq!(auto_score(&blank).0, 1);
        let start = Observation { frames: 0, shots: vec![], called: vec!["_f".into()], ..menu() };
        assert_eq!(auto_score(&start).0, 0);
    }

    #[test]
    fn spots_regressions_against_the_previous_score() {
        let crash = Observation { end: End::Crashed { reason: "memory fault".into(), at_s: 20.0 }, ..menu() };
        let blank = running(vec![shot(Some(Look::Black)); 3], false);
        let still = running(vec![shot(Some(Look::Content)); 3], false);
        let online = Observation { open_alerts: vec![Alert { title: "No internet connection".into(), message: String::new() }], ..menu() };
        let none = Observation::not_run(LoadError::Missing(vec!["X".into()]));
        assert_eq!(shortfall(8, &menu()), None);
        assert_eq!(shortfall(8, &still), None);
        assert_eq!(shortfall(8, &online), None);
        assert_eq!(shortfall(8, &crash), Some("Stops: memory fault".into()));
        assert_eq!(shortfall(3, &blank), Some("Black screen".into()));
        assert_eq!(shortfall(2, &blank), Some("Black screen".into()));
        assert_eq!(shortfall(1, &crash), None);
        assert_eq!(shortfall(1, &none), Some("Missing: X".into()));
        assert_eq!(shortfall(0, &none), None);
    }

    #[test]
    fn keeps_verified_scores_and_updates_automatic_ones() {
        let mut verified = Game::new("A", 8, "Playable");
        verified.verified = true;
        let (g, r) = decide(verified.clone(), true, false, &menu(), false);
        assert_eq!((g.score, g.status.as_str(), g.verified, r), (8, "Playable", true, None));

        let crash = Observation { end: End::Crashed { reason: "memory fault".into(), at_s: 20.0 }, ..menu() };
        let (g, r) = decide(verified.clone(), true, false, &crash, false);
        assert_eq!((g.score, g.verified), (8, true));
        assert_eq!(r.map(|r| (r.previous_score, r.observed, r.accepted)), Some((8, "Stops: memory fault".into(), false)));
        let (g, r) = decide(verified.clone(), true, false, &crash, true);
        assert_eq!((g.score, g.status.as_str(), g.verified), (1, "Stops: memory fault", false));
        assert!(r.is_some_and(|r| r.accepted));

        let auto = Game::new("B", 3, "Reaches its title or menus");
        let still = running(vec![shot(Some(Look::Content)); 3], false);
        let (g, r) = decide(auto.clone(), true, false, &still, false);
        assert_eq!((g.score, g.status.as_str(), r), (2, "Stays on its first screen", None));
        let (g, r) = decide(auto.clone(), true, false, &crash, false);
        assert_eq!((g.score, r.is_some()), (3, true));
        let blank = running(vec![shot(Some(Look::Black)); 3], false);
        let (g, r) = decide(Game::new("B", 2, "Black screen"), true, false, &blank, false);
        assert_eq!((g.score, r), (2, None));
        let (g, r) = decide(Game::new("B", 7, "Edited by hand"), true, true, &menu(), false);
        assert_eq!((g.score, g.verified, r), (7, true, None));

        let (g, _) = decide(Game::new("C", 0, ""), false, false, &menu(), false);
        assert_eq!((g.score, g.verified), (3, false));
    }

    #[test]
    fn caps_perfect_scores_when_features_are_missing() {
        let mut perfect = Game::new("A", 10, "Perfect");
        perfect.verified = true;
        let mut o = menu();
        let (g, _) = decide(perfect.clone(), true, false, &o, false);
        assert_eq!(g.score, 10);
        o.missing = vec!["_umask".into(), "@selector(addConstraint:)".into()];
        let (g, _) = decide(perfect, true, false, &o, false);
        assert_eq!((g.score, g.missing.len()), (9, 2));
    }
}
