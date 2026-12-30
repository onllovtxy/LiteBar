//! A game can consume the keyboard hook while Windows still reports Start
//! coming to the foreground. Resolve that case without elevating Smooth or
//! installing anything in the game. Only a visible launcher may be toggled.
use super::*;

#[derive(Clone, Copy)]
struct Game {
    window: isize,
    pid: u32,
    monitor: isize,
}

impl Game {
    fn live(self) -> bool {
        self.pid != 0 && wins::pid(util::hwnd(self.window)) == self.pid
    }
}

#[derive(Clone, Copy)]
struct Pending {
    host: isize,
    game: Game,
    show: bool,
    sent: bool,
    tries: u8,
}

#[derive(Default)]
pub(super) struct GameStart {
    last: Option<Game>,
    // Hook and foreground events may arrive in either order.
    intent: Option<(Instant, bool)>,
    pending: Option<Pending>,
    ignored: isize,
}

fn should_open(open: bool, recent: Option<(Duration, bool)>) -> bool {
    match recent {
        Some((age, true)) if age < Duration::from_millis(800) => open,
        Some((age, false)) if age < Duration::from_millis(500) => false,
        _ => !open,
    }
}

#[derive(PartialEq, Debug)]
enum Action {
    Wait,
    Dismiss,
    Finish,
    Cancel,
}

fn next(sent: bool, host: bool, visible: bool, safe: bool, tries: u8) -> Action {
    if !safe || tries >= 16 {
        Action::Cancel
    } else if sent && visible {
        // Explorer may release foreground before the launcher has closed.
        Action::Wait
    } else if !host {
        if sent {
            Action::Finish
        } else {
            Action::Cancel
        }
    } else if visible && !sent {
        Action::Dismiss
    } else {
        Action::Wait
    }
}

impl App {
    fn bridge_enabled(&self) -> bool {
        !self.run.hands_off && self.st.cfg.general.win_key && !self.st.cfg.search.windows_start && self.visible && self.failed < GIVE_BACK
    }

    pub(super) fn remember_game(&mut self, window: isize, monitor: isize) {
        if self.bridge_enabled() && self.start_origin.is_none() {
            let pid = wins::pid(util::hwnd(window));
            if self.game_start.last.is_none_or(|g| (g.window, g.pid) != (window, pid)) {
                self.game_start.intent = None;
            }
            self.game_start.last = Some(Game { window, pid, monitor });
        }
    }

    pub(crate) fn start_key(&mut self) {
        let front = wins::foreground();
        self.observe_launcher(front);
        if self.game_start.pending.is_some() {
            // The foreground event won the race. Its decision already
            // accounts for this press.
            return;
        }
        let show = self.shown.panel.is_none() || self.soft;
        self.game_start.intent = Some((Instant::now(), show));
        if show {
            self.open_start_from(front, wins::fullscreen(front));
        } else {
            self.close(true);
        }
    }

    pub(super) fn observe_launcher(&mut self, front: isize) {
        if !self.bridge_enabled() {
            self.game_start = GameStart::default();
            return;
        }
        if self.game_start.ignored != front {
            self.game_start.ignored = 0;
        }
        if self.game_start.pending.is_some() || self.screens.iter().any(|s| s.input == front) {
            return;
        }
        if let Some(monitor) = wins::fullscreen(front) {
            self.remember_game(front, monitor);
            return;
        }
        let Some(game) = self.game_start.last else { return };
        if wins::shell_transition(front) || front == self.game_start.ignored {
            return;
        }
        if !game.live() || !wins::start_host(front) {
            self.game_start.last = None;
            return;
        }
        let open = self.panel() == Some(&What::Start) && !self.soft;
        let recent = self.game_start.intent.map(|(at, show)| (at.elapsed(), show));
        self.game_start.pending = Some(Pending { host: front, game, show: should_open(open, recent), sent: false, tries: 0 });
        self.after(Tick::NativeStart, 0);
    }

    pub(super) fn follow_launcher(&mut self) {
        let Some(mut p) = self.game_start.pending.take() else { return };
        let front = wins::foreground();
        if front != p.host && wins::start_host(front) {
            p.host = front;
        }
        let host = front == p.host;
        let safe = self.bridge_enabled() && p.game.live() && (host || front == p.game.window || wins::shell_transition(front) || self.screens.iter().any(|s| s.input == front));
        let action = next(p.sent, host, safe && (host || p.sent) && wins::launcher_visible(front), safe, p.tries);
        match action {
            Action::Dismiss => {
                if !wins::dismiss_launcher(p.host) {
                    self.end_launcher(p.host);
                    return;
                }
                p.sent = true;
                if self.st.cfg.general.replace_taskbar {
                    taskbar::cover();
                    self.after(Tick::Cover, 200);
                }
            }
            Action::Wait => {}
            Action::Finish => {
                self.game_start.intent = Some((Instant::now(), p.show));
                if p.show {
                    if let Some(origin) = self.start_origin {
                        win::focus(origin.input);
                        self.start_origin = Some(StartOrigin { may_retry: true, ..origin });
                        self.after(Tick::StartFocus, 100);
                    } else {
                        self.open_start_from(p.game.window, Some(p.game.monitor));
                    }
                } else {
                    self.close(false);
                    if front != p.game.window {
                        wins::activate(p.game.window);
                    }
                }
                return;
            }
            Action::Cancel => {
                if !safe {
                    self.game_start.last = None;
                }
                self.end_launcher(p.host);
                return;
            }
        }
        p.tries += 1;
        self.game_start.pending = Some(p);
        self.after(Tick::NativeStart, 25);
    }

    fn end_launcher(&mut self, host: isize) {
        self.game_start.ignored = host;
        if self.start_origin.is_some() {
            self.after(Tick::StartFocus, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_press_makes_one_decision() {
        assert!(should_open(false, None));
        assert!(!should_open(true, None));
        assert!(should_open(true, Some((Duration::from_millis(100), true))));
        assert!(!should_open(false, Some((Duration::from_millis(90), false))));
        assert!(!should_open(true, Some((Duration::from_secs(1), true))));
        assert!(should_open(false, Some((Duration::from_secs(1), false))));
    }

    #[test]
    fn wait_for_visibility_toggle_once_then_yield_to_the_game() {
        assert_eq!(next(false, true, false, true, 0), Action::Wait);
        assert_eq!(next(false, true, true, true, 1), Action::Dismiss);
        assert_eq!(next(true, true, true, true, 2), Action::Wait);
        assert_eq!(next(true, true, false, true, 3), Action::Wait);
        assert_eq!(next(true, false, true, true, 3), Action::Wait);
        assert_eq!(next(true, false, false, true, 4), Action::Finish);
        assert_eq!(next(false, false, false, true, 1), Action::Cancel);
        assert_eq!(next(true, false, false, false, 2), Action::Cancel);
        assert_eq!(next(true, true, true, true, 16), Action::Cancel);
    }
}
