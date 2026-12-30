use super::*;

const MOST_OPEN: usize = 8;
fn open_programs(st: &State) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = vec![];
    for w in &st.wins {
        let exe = file_name(&w.exe);
        if !exe.is_empty() && !v.iter().any(|o| o.0.eq_ignore_ascii_case(exe)) {
            let app = st.tasks.iter().find(|t| t.windows.contains(&w.hwnd));
            v.push((exe.into(), app.map_or_else(|| smooth_platform::util::file_stem(exe), |t| st.app_name(&t.id))));
        }
    }
    v.sort_by_key(|o| o.1.to_lowercase());
    v
}
pub(super) fn scrolling(l: &mut List) {
    let st = l.ui.st;
    let c = &st.cfg.scroll;
    let open = open_programs(st);
    let name = |app: &str| open.iter().find(|o| is(&o.0, app) || is(app, &o.0)).map_or_else(|| smooth_platform::util::file_stem(app), |o| o.1.clone());

    l.toggle(tr("Scroll smoothly"), "", c.on, |c| c.scroll.on ^= true);
    if st.wheel_taken {
        l.note(tr("Waiting for the separate SmoothScroll to close."));
    }
    l.section(tr("Where"));
    l.pick(tr("Works in"), "", picks!(c.reach, scroll.reach; tr("Only these apps") => Reach::Listed, tr("All except these") => Reach::Others));
    for app in c.listed() {
        let gone = app.clone();
        l.button(&name(app), app, tr("Remove"), Act::Set(Rc::new(move |c| c.scroll.listed_mut().retain(|x| *x != gone))));
    }
    l.field(tr("Add an app"), tr("The name of its program, then Enter"), Field::Program, "app.exe");
    let mut free = open.iter().filter(|o| !c.listed().iter().any(|a| is(&o.0, a))).take(MOST_OPEN).peekable();
    if free.peek().is_some() {
        l.section(tr("Open now"));
    }
    for (exe, name) in free {
        let new = exe.clone();
        l.button(name, exe, tr("Add"), Act::Set(Rc::new(move |c| c.scroll.list(&new))));
    }

    let app = st.program.as_deref();
    let own = app.and_then(|a| c.own_name(a)).is_some();
    let reset: Option<Act> = match app.map(String::from) {
        Some(a) => own.then(|| Act::Set(Rc::new(move |c| c.scroll.share(&a)))),
        None => (c.feel != Feel::default()).then(|| Act::Set(Rc::new(|c| c.scroll.feel = Feel::default()))),
    };
    l.section_with(tr("How it feels"), tr("Reset"), reset);
    whose(l, app, own, &open, &name);
    let f = c.feel_of(app);
    for d in Dial::ALL {
        let title = match d {
            Dial::Speed => tr("Speed"),
            Dial::Glide => tr("Glide"),
            Dial::Boost => tr("Boost for quick turns"),
            Dial::Soft => tr("Soft start"),
        };
        l.slider(title, d.text(f).as_deref().unwrap_or(tr("Off")), d.place(f), Slide::Wheel(d));
    }
    let flip = |g: fn(&mut Feel)| {
        let app = st.program.clone();
        Act::Set(Rc::new(move |c: &mut Config| c.scroll.change(app.as_deref(), g)))
    };
    l.switch(tr("Shift scrolls sideways"), "", f.shift_sideways, flip(|f| f.shift_sideways ^= true));
    l.switch(tr("Reverse up and down"), "", f.reverse, flip(|f| f.reverse ^= true));
    l.switch(tr("Reverse left and right"), "", f.reverse_sideways, flip(|f| f.reverse_sideways ^= true));
    l.section(tr("Good to know"));
    l.note(tr(
        "Chrome, Edge and Brave glide by themselves too. Switch off “Smooth Scrolling” at chrome://flags there, or pages glide twice. Programs that run as administrator keep the wheel of Windows.",
    ));
}
pub(super) fn whose(l: &mut List, app: Option<&str>, own: bool, open: &[(String, String)], name: &dyn Fn(&str) -> String) {
    let c = &l.ui.st.cfg.scroll;
    let sub = match app {
        None => tr("Shared by all without settings of their own"),
        Some(_) if own => tr("Has settings of its own"),
        Some(_) => tr("Follows the shared ones until you change something"),
    };
    let mut all: Vec<Option<&str>> = vec![None];
    let listed = c.apps.iter().filter(|_| c.reach == Reach::Listed);
    let covered = open.iter().map(|o| &o.0).filter(|o| c.covers(o));
    for a in listed.chain(c.own.keys()).chain(covered).map(String::as_str).chain(app) {
        if !all.iter().flatten().any(|x| is(file_name(x), a)) {
            all.push(Some(a));
        }
    }
    let Some(q) = l.row(tr("Settings for"), sub, 230.0) else { return };
    let mut r = rect(q.right() - 230.0, q.cy() - 17.0, 230.0, 34.0);
    l.ui.p.fill(r, 12.0, l.ui.c.well);
    let n = all.len();
    let at = all.iter().position(|x| x.zip(app).map_or(*x == app, |(x, a)| is(file_name(x), a))).unwrap_or(0);
    for (r, glyph, label, to) in [(r.cut_left(34.0), g::LEFT, tr("Previous app"), at + n - 1), (r.cut_right(34.0), g::RIGHT, tr("Next app"), at + 1)] {
        l.ui.icon_button(r, glyph, label, Act::Program(all[to % n].map(String::from)));
    }
    l.ui.center(&app.map_or_else(|| tr("All apps").to_string(), name), r, 12.5, 600, l.ui.c.text);
}
