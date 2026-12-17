use super::*;
use Action::*;

impl Workspace {
    pub(in crate::workspace) fn apply_dock_placement(
        &mut self,
        layout: &Layout,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A layout changes placement. It never discards the current groups or pinboards.
        self.docks.layout.next = self.docks.layout.next.max(layout.next);
        let mut current = std::mem::take(&mut self.docks.layout.panels);
        let mut panels = Vec::new();
        for saved in &layout.panels {
            if let Some(n) = current.iter().position(|d| d.id == saved.id) {
                let old = current.remove(n);
                panels.push(Panel {
                    tabs: old.tabs,
                    name: old.name,
                    active: old.active,
                    split: old.split,
                    ..saved.clone()
                });
            } else {
                let mut copy = saved.clone();
                for p in &mut copy.tabs {
                    if let Page::Folder { key, .. } = p {
                        *key = self.docks.layout.alloc();
                    }
                }
                panels.push(copy);
            }
        }
        for d in &mut current {
            d.open = false;
        }
        panels.extend(current);
        self.docks.layout.panels = panels;
        self.docks.layout.hidden = layout.hidden;
        self.docks.edit = None;
        self.docks.focus = None;
        self.wake_docks(w, cx);
    }
    pub(super) fn dock_folder(
        &mut self,
        id: u64,
        path: PathBuf,
        activate: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = self.docks.layout.alloc();
        if let Some(d) = self.docks.layout.get(id) {
            let page = Page::Folder {
                key,
                paths: vec![path],
            };
            if activate {
                d.add(page);
            } else {
                d.tabs.push(page);
            }
            self.wake_docks(w, cx);
        }
    }
    pub(super) fn dock_attach(
        &mut self,
        id: u64,
        ix: usize,
        split: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.tabs.get(ix) else { return };
        if tab.pinned
            || self.page_title(tab.view().entity_id()).is_some()
            || self.tab_has_home(ix)
            || self.docks.layout.panel(id).is_none()
        {
            return;
        }
        let paths: Vec<_> = tab
            .panes
            .iter()
            .filter_map(|p| p.view.read(cx).display_path().map(Path::to_path_buf))
            .collect();
        if paths.len() != tab.panes.len() {
            return;
        }
        if self.tabs.len() == 1 {
            self.open_tab(super::super::home(), 1, false, w, cx);
        }
        self.release_tab_widths();
        let tab = self.tabs.remove(ix);
        if self.active > ix || self.active >= self.tabs.len() {
            self.active = self.active.saturating_sub(1);
        }
        let key = self.docks.layout.alloc();
        self.docks.live.insert(key, tab);
        if let Some(d) = self.docks.layout.get(id) {
            let old = d.active;
            d.add(Page::Folder { key, paths });
            if split {
                d.split = Some(d.active);
                d.active = old;
            }
        }
        self.focus_active(w, cx);
        self.raise_dock(id);
        cx.notify();
    }
    fn return_page(&mut self, page: Page, restore: bool, w: &mut Window, cx: &mut Context<Self>) {
        match page {
            Page::Folder { key, paths } => {
                let live = self.docks.live.remove(&key);
                if !restore {
                    return;
                }
                if let Some(tab) = live {
                    self.release_tab_widths();
                    self.tabs.push(tab);
                    self.activate(self.tabs.len() - 1, w, cx);
                } else if let Some(path) = paths.first() {
                    self.open_tab(path.clone(), self.tabs.len(), true, w, cx);
                    if let Some(next) = paths.get(1) {
                        self.split(self.active, next.clone(), w, cx);
                    }
                }
            }
            Page::Board(b) => self.docks.layout.closed.push(b),
            Page::Source(_) => {}
        }
    }
    pub(super) fn raise_dock(&mut self, id: u64) {
        if let Some(n) = self.docks.layout.panels.iter().position(|d| d.id == id) {
            let d = self.docks.layout.panels.remove(n);
            self.docks.layout.panels.push(d);
            self.docks.focus = Some(id);
            self.docks.layout.hidden = false;
        }
    }
    pub(in crate::workspace) fn dock_tab_move(
        &mut self,
        from: u64,
        n: usize,
        to: u64,
        at: Option<usize>,
        split: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.docks.layout.panel(to).is_none() {
            return;
        }
        let Some(page) = self.docks.layout.get(from).and_then(|d| d.take(n)) else {
            return;
        };
        if let Some(d) = self.docks.layout.get(to) {
            let pos = at.unwrap_or(d.tabs.len()).min(d.tabs.len());
            let old = d.active + usize::from(pos <= d.active);
            d.tabs.insert(pos, page);
            d.active = pos;
            d.split = (split && old < d.tabs.len() && old != pos).then_some(old);
            d.open = true;
            d.shown = true;
        }
        if let Some(d) = self.docks.layout.get(from)
            && d.tabs.is_empty()
        {
            d.tabs.push(Page::Board(Default::default()));
        }
        self.docks.groups.clear();
        self.raise_dock(to);
        self.wake_docks(w, cx);
        cx.notify();
    }
    pub(in crate::workspace) fn dock_action(
        &mut self,
        cmd: Action,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.docks.edit = None;
        if cmd != Manager {
            self.docks.manager = false;
        }
        match cmd {
            Manager => self.docks.manager = !self.docks.manager,
            Toggle => {
                self.docks.layout.hidden = !self.docks.layout.hidden;
                if self.docks.layout.hidden {
                    self.docks.focus = None;
                    self.focus_active(w, cx);
                }
            }
            New | Desktop | Restore(_) => {
                let board = match cmd {
                    Restore(n) if n < self.docks.layout.closed.len() => {
                        self.docks.layout.closed.remove(n)
                    }
                    Restore(_) => return,
                    Desktop => super::Board {
                        name: t!("dock.desktop").into_owned(),
                        ..Default::default()
                    },
                    _ => super::Board::default(),
                };
                let id = self.docks.layout.add(board);
                self.raise_dock(id);
                if cmd == Desktop {
                    self.desktop_board(id, cx);
                }
            }
            Detach(id) => {
                self.raise_dock(id);
                if let Some(d) = self.docks.layout.get(id) {
                    d.open = true;
                    if d.desktop.take().is_none() {
                        d.desktop = DesktopPlace::from_window(d, w, cx);
                    } else if d.edge == Some(super::Edge::Top) {
                        d.edge = None;
                    }
                    d.shown = true;
                    d.pinned = false;
                }
            }
            Delete(id) => {
                if let Some(ix) = self.docks.layout.panels.iter().position(|d| d.id == id) {
                    let d = self.docks.layout.panels.remove(ix);
                    for mut page in d.tabs {
                        if let Page::Board(board) = &mut page
                            && board.name.is_empty()
                        {
                            board.name = d.name.clone();
                        }
                        self.return_page(page, true, w, cx);
                    }
                    self.docks.focus = None;
                    self.docks.groups.retain(|(did, _), _| *did != id);
                    self.focus_active(w, cx);
                }
            }
            Hide(id) => {
                if let Some(d) = self.docks.layout.get(id) {
                    d.open = false;
                }
                self.docks.focus = None;
                self.focus_active(w, cx);
            }
            Open(id)
            | Collapse(id)
            | Pin(id)
            | Select(id, _)
            | Form(id, _)
            | Edge(id, _)
            | Overlay(id, _)
            | Tools(id, _)
            | Source(id, _)
            | Board(id) => {
                self.raise_dock(id);
                let Some(d) = self.docks.layout.get(id) else {
                    return;
                };
                d.open = true;
                match cmd {
                    Open(_) => d.shown = true,
                    Collapse(_) => {
                        d.shown = !d.shown;
                        d.pinned = false;
                    }
                    Pin(_) => {
                        d.pinned = !d.pinned;
                        d.shown = true;
                    }
                    Select(_, n) => d.activate(n),
                    Form(_, form) => {
                        d.form = form;
                        d.edge = None;
                        d.pinned = false;
                        d.shown = form == super::Form::Float;
                    }
                    Edge(_, edge) => {
                        d.edge = Some(edge);
                        d.shown = false;
                        d.pinned = false;
                    }
                    Overlay(_, overlay) => d.overlay = overlay,
                    Tools(_, edge) => d.tools = edge,
                    Board(_) => {
                        let number = d.tabs.len() + 1;
                        d.add(Page::Board(super::Board {
                            name: format!("{} {}", t!("dock.board"), number),
                            ..Default::default()
                        }));
                    }
                    Source(_, s) => {
                        if let Some(n) = d
                            .tabs
                            .iter()
                            .position(|p| matches!(p,Page::Source(current) if *current==s))
                        {
                            d.activate(n);
                        } else {
                            d.add(Page::Source(s));
                        }
                    }
                    _ => {}
                }
                if !d.shown {
                    self.docks.focus = None;
                    self.focus_active(w, cx);
                }
            }
            Folder(id) => {
                let path = self
                    .active_view()
                    .read(cx)
                    .display_path()
                    .map_or_else(super::super::home, Path::to_path_buf);
                self.raise_dock(id);
                self.dock_folder(id, path, true, w, cx);
            }
            Collect(id) => self.dock_attach(id, self.active, false, w, cx),
            Back(id, n) | Close(id, n) => {
                if let Some(d) = self.docks.layout.get(id)
                    && let Some(mut page) = d.take(n)
                {
                    if let Page::Board(b) = &mut page
                        && b.name.is_empty()
                    {
                        b.name = d.name.clone();
                    }
                    if d.tabs.is_empty() {
                        d.tabs.push(Page::Board(Default::default()));
                    }
                    self.docks.groups.clear();
                    self.return_page(page, matches!(cmd, Back(..)), w, cx);
                }
            }
            Split(id, n) => {
                if let Some(d) = self.docks.layout.get(id) {
                    d.split = if d.split.is_some() {
                        None
                    } else if n != d.active {
                        Some(n)
                    } else {
                        (0..d.tabs.len()).find(|i| *i != d.active)
                    };
                }
            }
            Rename(id) | Search(id) => {
                self.raise_dock(id);
                self.dock_input(id, matches!(cmd, Rename(_)), w, cx);
            }
            Remove(id, n, ix, member) => {
                if let Some(b) = self.dock_board(id, n)
                    && ix < b.pins.len()
                {
                    if let Some(m) = member
                        && m < b.pins[ix].files.len()
                    {
                        b.pins[ix].files.remove(m);
                    }
                    if member.is_none() || b.pins[ix].files.is_empty() {
                        b.pins.remove(ix);
                    }
                    self.docks.groups.remove(&(id, n));
                }
            }
            Ungroup(id, n, ix) => {
                if let Some(b) = self.dock_board(id, n)
                    && ix < b.pins.len()
                {
                    let pin = b.pins.remove(ix);
                    b.add(pin.files, Some((pin.x, pin.y)));
                    self.docks.groups.remove(&(id, n));
                }
            }
        }
        self.wake_docks(w, cx);
        cx.notify();
    }
    pub(in crate::workspace) fn dock_key(
        &mut self,
        k: &gpui::Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let m = k.modifiers;
        let key = k.key.as_str();
        if m.alt && !m.control && key == "q" {
            self.dock_action(
                if m.shift || self.docks.layout.panels.is_empty() {
                    Manager
                } else {
                    Toggle
                },
                w,
                cx,
            );
            return true;
        }
        if self.docks.manager && key == "escape" {
            self.docks.manager = false;
            cx.notify();
            return true;
        }
        let Some(id) = self.docks.focus else {
            return false;
        };
        let Some(d) = self
            .docks
            .layout
            .panel(id)
            .filter(|d| d.open && d.shown && !self.docks.layout.hidden)
        else {
            return false;
        };
        if let Some(ed) = &self.docks.edit
            && ed.input.read(cx).focus_handle(cx).is_focused(w)
        {
            if !ed.rename && matches!(key, "up" | "down") {
                let len = self
                    .dock_results(id, ed.input.read(cx).text(), cx)
                    .len()
                    .max(1);
                let next = if key == "up" {
                    (ed.cursor + len - 1) % len
                } else {
                    (ed.cursor + 1) % len
                };
                self.docks.edit.as_mut().unwrap().cursor = next;
                cx.notify();
                return true;
            }
            return false;
        }
        let action = match (m.control, m.alt, m.shift, key) {
            (false, true, true, "p") if d.edge.is_some() => Pin(id),
            (true, false, false, "f") => Search(id),
            (true, false, false, "w") => Close(id, d.active),
            (true, false, false, "t") => Folder(id),
            _ => return false,
        };
        self.dock_action(action, w, cx);
        true
    }
    fn dock_input(&mut self, id: u64, rename: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.docks.layout.get(id) else {
            return;
        };
        d.open = true;
        d.shown = true;
        let name = d.name.clone();
        let input = cx.new(|cx| {
            let mut t = TextInput::new(t!("dock.query").into_owned(), cx);
            if rename {
                t.set_text(name, cx);
                t.select_all_text(cx);
            }
            t
        });
        let events = cx.subscribe_in(&input, w, move |ws, input, event, w, cx| {
            let value = input.read(cx).committed_text();
            match event {
                InputEvent::Changed => {
                    if let Some(ed) = &mut ws.docks.edit {
                        ed.cursor = 0;
                    }
                }
                InputEvent::Cancel if !rename && !value.is_empty() => {
                    input.update(cx, |i, cx| i.set_text("", cx))
                }
                InputEvent::Confirm if !rename => {
                    let cursor = ws.docks.edit.as_ref().map_or(0, |e| e.cursor);
                    if let Some(hit) = ws.dock_results(id, &value, cx).into_iter().nth(cursor) {
                        ws.dock_hit(id, hit, w, cx);
                    }
                }
                _ => {
                    if matches!(event, InputEvent::Confirm)
                        && !value.trim().is_empty()
                        && let Some(d) = ws.docks.layout.get(id)
                    {
                        d.name = value.trim().to_owned();
                    }
                    ws.docks.edit = None;
                    ws.focus_active(w, cx);
                }
            }
            cx.notify();
        });
        w.focus(&input.read(cx).focus_handle(cx), cx);
        self.docks.edit = Some(Edit {
            id,
            rename,
            input,
            cursor: 0,
            _events: events,
        });
    }
}
