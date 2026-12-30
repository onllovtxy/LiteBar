//! What agents are doing. Those of GitHub Copilot are worked out in `copilot`.
use crate::config::Agents;

/// The program an agent works in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Maker {
    #[default]
    Copilot,
}
impl Maker {
    pub const ALL: [Maker; 1] = [Maker::Copilot];
    pub fn name(self) -> &'static str {
        self.apps()[0]
    }
    /// The apps that show its agents.
    pub fn apps(self) -> &'static [&'static str] {
        match self {
            Maker::Copilot => &["GitHub Copilot"],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Stopped by the user, or never started.
    Idle,
    Working,
    /// It has asked something.
    Question,
    /// It wants to do something it may not do by itself.
    Approval,
    Done,
    Failed,
}
impl Phase {
    /// Nothing happens until the user does something.
    pub fn waits(self) -> bool {
        matches!(self, Phase::Question | Phase::Approval)
    }
    pub fn wanted(self, by: Agents) -> bool {
        match by {
            Agents::Off => false,
            Agents::Needed => self.waits() || self == Phase::Failed,
            Agents::All => self.waits() || matches!(self, Phase::Failed | Phase::Done),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Agent {
    pub id: String,
    pub title: String,
    pub project: String,
    pub run: String,
    pub phase: Phase,
    pub by: Maker,
    /// The process that runs it and those that started that one, the nearest first, if they are known.
    pub within: Vec<u32>,
}

/// What the user may want to hear about since the last look. That a thread seen for the first time is over is no news:
/// it has only been renamed or opened again. That it waits for the user is.
pub fn news<'a>(was: &[Agent], now: &'a [Agent]) -> Vec<&'a Agent> {
    now.iter()
        .filter(|a| {
            let before = was.iter().find(|b| b.id == a.id);
            match a.phase {
                Phase::Idle | Phase::Working => false,
                Phase::Question | Phase::Approval => before.is_none_or(|b| b.phase != a.phase),
                Phase::Done | Phase::Failed => before.is_some_and(|b| b.run != a.run || b.phase == Phase::Working || b.phase.waits()),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn one(run: &str, phase: Phase) -> Agent {
        Agent { id: "a".into(), title: "a".into(), project: String::new(), run: run.into(), phase, by: Maker::Copilot, within: vec![] }
    }
    #[test]
    fn only_changes_are_news() {
        let phases = |was: &[Agent], now: &[Agent]| news(was, now).iter().map(|a| a.phase).collect::<Vec<_>>();
        assert_eq!(phases(&[one("1", Phase::Working)], &[one("1", Phase::Done)]), [Phase::Done]);
        assert_eq!(phases(&[one("1", Phase::Done)], &[one("2", Phase::Done)]), [Phase::Done]);
        assert_eq!(phases(&[one("1", Phase::Done)], &[one("1", Phase::Done)]), []);
        assert_eq!(phases(&[], &[one("1", Phase::Done)]), []);
        assert_eq!(phases(&[one("1", Phase::Working)], &[one("1", Phase::Idle)]), []);
        assert_eq!(phases(&[one("1", Phase::Working)], &[one("1", Phase::Question)]), [Phase::Question]);
        assert_eq!(phases(&[], &[one("1", Phase::Question)]), [Phase::Question]);
        assert_eq!(phases(&[one("1", Phase::Question)], &[one("1", Phase::Question)]), []);
        assert!(!Phase::Done.wanted(Agents::Needed) && Phase::Done.wanted(Agents::All) && !Phase::Question.wanted(Agents::Off));
    }
}
