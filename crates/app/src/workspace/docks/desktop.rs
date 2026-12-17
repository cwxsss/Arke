//! A detached dock is still a panel of the owning workspace. Only its window changes.
use super::*;
use crate::theme::UiFont as _;
use gpui::{Bounds, KeyDownEvent, WindowBounds, WindowKind, WindowOptions, point, size};
use std::rc::Rc;
use view::{panel_size, unit};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct DesktopPlace {
    display: u64,
    // Logical pixels relative to the usable area of the target monitor.
    x: f32,
    y: f32,
}

type Display = Rc<dyn gpui::PlatformDisplay>;

impl DesktopPlace {
    fn display(self, cx: &App) -> Option<Display> {
        cx.find_display(self.display.into())
            .or_else(|| crate::window_place::main_display(cx))
    }

    pub(super) fn available(self, cx: &App) -> Option<(f32, f32)> {
        let room = self.display(cx)?.visible_bounds().size;
        Some((
            f32::from(room.width) / unit(),
            f32::from(room.height) / unit(),
        ))
    }

    pub(super) fn from_window(d: &Panel, w: &Window, cx: &App) -> Option<Self> {
        let display = w
            .display(cx)
            .or_else(|| crate::window_place::main_display(cx))?;
        let relative = w.bounds().origin - display.visible_bounds().origin;
        Some(Self {
            display: display.id().into(),
            x: f32::from(relative.x) + d.x * unit(),
            y: f32::from(relative.y) + d.y * unit(),
        })
    }

    pub(super) fn drag(
        w: &Window,
        cursor: Point<Pixels>,
        m: &Motion,
        cx: &App,
    ) -> Option<(Self, Option<Edge>)> {
        let (display, pointer) = pointer_on_screen(w, cursor, cx)?;
        let work = display.visible_bounds();
        let relative = pointer - work.origin;
        let [x, y, width, height] = m.rect;
        let mut place = Self {
            display: display.id().into(),
            x: f32::from(relative.x - m.start.x) + x * unit(),
            y: f32::from(relative.y - m.start.y) + y * unit(),
        };
        let (mw, mh) = (f32::from(work.size.width), f32::from(work.size.height));
        let (width, height) = (width * unit(), height * unit());
        let edge = snap(place.x, place.y, width, height, mw, mh, 14. * unit());
        match edge {
            Some(Edge::Left) => place.x = 0.,
            Some(Edge::Right) => place.x = mw - width,
            Some(Edge::Top) => place.y = 0.,
            Some(Edge::Bottom) => place.y = mh - height,
            None => {}
        }
        Some((place, edge))
    }

    fn frame(self, panel: &Panel, cx: &App) -> Option<(Display, Bounds<Pixels>)> {
        let screen = self.display(cx)?;
        let work = screen.visible_bounds();
        let (width, height) = panel_size(panel);
        let size = size(
            theme::scaled_px(width).min(work.size.width),
            theme::scaled_px(height).min(work.size.height),
        );
        let mut origin = work.origin + point(px(self.x), px(self.y));
        let right = work.right() - size.width;
        let bottom = work.bottom() - size.height;
        origin.x = origin.x.max(work.left()).min(right);
        origin.y = origin.y.max(work.top()).min(bottom);
        match panel.edge {
            Some(Edge::Left) => origin.x = work.left(),
            Some(Edge::Right) => origin.x = right,
            Some(Edge::Top) => origin.y = work.top(),
            Some(Edge::Bottom) => origin.y = bottom,
            None => {}
        }
        Some((screen, Bounds::new(origin, size)))
    }
}

fn snap(x: f32, y: f32, width: f32, height: f32, mw: f32, mh: f32, threshold: f32) -> Option<Edge> {
    [
        (x, Edge::Left),
        (mw - x - width, Edge::Right),
        (y, Edge::Top),
        (mh - y - height, Edge::Bottom),
    ]
    .into_iter()
    .filter(|(distance, _)| *distance <= threshold)
    .min_by(|a, b| a.0.total_cmp(&b.0))
    .map(|(_, edge)| edge)
}

fn pointer_on_screen(
    w: &Window,
    cursor: Point<Pixels>,
    cx: &App,
) -> Option<(Display, Point<Pixels>)> {
    // Convert through device pixels before comparing displays with different scaling.
    #[cfg(windows)]
    if crate::shell::window_ref(w).is_some() {
        let (x, y) = crate::popup::to_screen(w, cursor);
        if let Some((id, width)) = crate::platform::sys::dock_monitor(x, y)
            && let Some(screen) = cx.find_display(id)
            && let Some(scale) =
                crate::window_place::monitor_scale(width, f32::from(screen.bounds().size.width))
        {
            return Some((screen, point(px(x as f32 / scale), px(y as f32 / scale))));
        }
    }
    let pointer = w.bounds().origin + cursor;
    let display = cx
        .displays()
        .into_iter()
        .find(|d| d.bounds().contains(&pointer))
        .or_else(|| w.display(cx))
        .or_else(|| crate::window_place::main_display(cx))?;
    Some((display, pointer))
}

struct DesktopDock {
    owner: gpui::WeakEntity<Workspace>,
    id: u64,
    last: Bounds<Pixels>,
}

pub(crate) fn is_host(window: gpui::AnyWindowHandle) -> bool {
    window.downcast::<DesktopDock>().is_some()
}

impl Workspace {
    fn desktop_panel(&self, id: u64) -> Option<&Panel> {
        self.docks
            .layout
            .panel(id)
            .filter(|p| p.desktop.is_some() && p.open && !self.docks.layout.hidden)
    }

    pub(super) fn sync_desktop_docks(&mut self, cx: &mut Context<Self>) {
        if self.docks.layout.hidden {
            return;
        }
        for panel in &self.docks.layout.panels {
            let id = panel.id;
            if !panel.open || panel.desktop.is_none() || !self.docks.hosts.insert(id) {
                continue;
            }
            let weak = cx.weak_entity();
            // open_window draws immediately, after the owner's render borrow has ended.
            App::defer(cx, move |cx| {
                let Some(owner) = weak.upgrade() else { return };
                let opened = DesktopDock::open(&owner, id, cx);
                if !opened {
                    owner.update(cx, |ws, cx| {
                        ws.docks.hosts.remove(&id);
                        if ws.desktop_panel(id).is_some()
                            && let Some(p) = ws.docks.layout.get(id)
                        {
                            p.desktop = None;
                            p.edge = None;
                            cx.notify();
                        }
                    });
                }
            });
        }
    }
}

impl DesktopDock {
    fn open(owner: &Entity<Workspace>, id: u64, cx: &mut App) -> bool {
        let ws = owner.read(cx);
        let Some(panel) = ws.desktop_panel(id) else {
            return false;
        };
        let Some((screen, frame)) = panel.desktop.and_then(|p| p.frame(panel, cx)) else {
            return false;
        };
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(frame)),
            display_id: Some(screen.id()),
            kind: WindowKind::PopUp,
            titlebar: None,
            is_resizable: false,
            is_minimizable: false,
            focus: false,
            app_id: crate::app_windows::window_app_id(),
            ..Default::default()
        };
        let result = cx.open_window(options, |w, cx| {
            let weak = owner.downgrade();
            w.on_window_should_close(cx, move |_, cx| {
                let _ = weak.update(cx, |ws, cx| {
                    if let Some(p) = ws.docks.layout.get(id) {
                        p.open = false;
                    }
                    ws.docks.hosts.remove(&id);
                    cx.notify();
                });
                true
            });
            cx.new(|cx| {
                cx.observe(owner, |_, _, cx| cx.notify()).detach();
                cx.observe_release_in(owner, w, |_, _, w, _| w.remove_window())
                    .detach();
                cx.observe_window_activation(w, move |this: &mut Self, w, cx| {
                    if !w.is_window_active() {
                        let _ = this.owner.update(cx, |ws, cx| {
                            if let Some(p) = ws.docks.layout.get(id)
                                && p.edge.is_some()
                                && p.shown
                                && !p.pinned
                            {
                                p.shown = false;
                                cx.notify();
                            }
                        });
                    }
                })
                .detach();
                Self {
                    owner: owner.downgrade(),
                    id,
                    last: frame,
                }
            })
        });
        if let Err(error) = result {
            log::warn!("Could not open desktop dock: {error:#}");
            return false;
        }
        true
    }
}

impl Render for DesktopDock {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::a11y::sync(w);
        let root = div()
            .id("desktop-dock")
            .debug_selector(|| "desktop-dock".into())
            .relative()
            .size_full()
            .ui_font()
            .bg(theme::overlay());
        let id = self.id;
        let content = self.owner.update(cx, |ws, cx| {
            let Some(d) = ws.desktop_panel(id) else {
                ws.docks.hosts.remove(&id);
                w.remove_window();
                return None;
            };
            if let Some((screen, frame)) = d.desktop.and_then(|p| p.frame(d, cx))
                && self.last != frame
            {
                self.last = frame;
                if let Some(hwnd) = crate::shell::window_ref(w) {
                    let monitor = u64::from(screen.id());
                    let bounds = screen.bounds();
                    // SetWindowPos sends synchronous move/size messages. Run after the
                    // window and App borrows have ended, just like the Properties window.
                    cx.foreground_executor()
                        .spawn(async move {
                            crate::platform::sys::move_window(hwnd, monitor, bounds, frame);
                        })
                        .detach();
                } else {
                    w.resize(frame.size);
                }
            }
            let panel = ws.dock_panel(d, 0., w, cx);
            let watch = ws.dock_watch(w, Some(id), cx);
            let menu = ws.render_sidebar_menu(w, cx);
            Some(
                div()
                    .size_full()
                    .child(panel)
                    .child(watch)
                    .children(menu)
                    .on_key_down(cx.listener(|ws, e: &KeyDownEvent, w, cx| {
                        if ws.menu.is_none() && ws.dock_key(&e.keystroke, w, cx) {
                            cx.stop_propagation();
                        }
                    })),
            )
        });
        root.children(content.ok().flatten())
    }
}
