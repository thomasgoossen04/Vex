# Designing the Mail Interface: Three-Pane Layout, State & Actions (`ui` + `uic`)

Now we move from protocols to pixels. Before writing UI code, it helps to understand **how Vex's
`ui` framework works** — because it is deliberately simpler and faster than traditional OOP widget
toolkits.

---

## 1. The `ui.View` mental model: declarative tree, per-frame arena, unidirectional actions

In classic GUI toolkits (Qt, Win32, GTK), you manually create, mutate, reparent, and destroy widget
objects when state changes — leading to stale UI bugs when two parts of the screen disagree.

In Vex (`pkgs/ui`), your entire UI is a **pure function of your application state**:

```mermaid
flowchart LR
    STATE["PostboxView State<br/>(selected folder, messages, composer text)"]
    RENDER["render(&mut self, &mut cx)<br/>builds Element tree in frame Arena"]
    LAYOUT["Layout + Paint<br/>(GPU / Software / HTML DOM)"]
    INPUT["User Click / Key / Shortcut<br/>dispatches Action { kind, data }"]
    ONACT["on_action(&mut self, act, &mut cx)<br/>mutates PostboxView State"]

    STATE --> RENDER --> LAYOUT --> INPUT --> ONACT --> STATE
```

Three rules make this fast and memory-safe:
1. **Per-frame Arena**: every `ui.row()`, `uic.btn()`, or `cx.fmt(...)` allocates out of `cx`'s
   per-frame `Arena`. At the end of the frame, the entire tree is freed in one pointer reset — zero
   GC pauses, zero `free` calls per widget.
2. **State lives in your `View` struct**: only persistent interactive buffers (such as `TextField`
   for search/recipient inputs and `uic.text_area.TextArea` for the email body) live on your view
   struct and are destroyed on shutdown.
3. **Actions are plain integers**: `Action { kind: u32, data: u64 }`. A button calls
   `.on_click_action(Action { kind: ACT_SELECT_MSG, data: i as u64 })` and `on_action` updates your
   state in one place.

---

## 2. Building Postbox's three-pane mail layout

Every power-user mail client shares the same ergonomic **three-pane layout**:
- **Pane 1 (Folders sidebar)**: Inbox, Sent, Drafts, Trash with unread counts (`uic.badge`) and
  vector icons (`uic.icon(LucideIcon.Inbox, 15.0)`).
- **Pane 2 (Message list)**: sender, subject, unread indicator, and a search box (`ui.text_input`).
- **Pane 3 (Reading / Compose pane)**: full message headers + body, or a live reply composer
  (`uic.text_area`).

Let's build a complete, runnable three-pane `PostboxView` and verify it headlessly using
`ui.render_static_html`!

```vex
module postbox_ui;

import std.fmt;
import std.mem.heap_allocator.HeapAllocator;
import std.string as str;
import ui;
import ui.controls.TextField;
import ui.cx.Cx;
import ui.element.Element;
import ui.event.Action;
import uic;
import uic.icons.LucideIcon;
import uic.text_area;
import uic.text_area.TextArea;
import uic.tokens.Size;
import uic.tokens.Tone;
import uic.tokens.Variant;

u32 ACT_SELECT_FOLDER = 1;
u32 ACT_SELECT_MSG = 2;
u32 ACT_TOGGLE_COMPOSE = 3;
u32 ACT_SEND = 4;

struct MailItem {
    string from;
    string subject;
    string body;
    bool unread;
}

struct PostboxView : ui.View {
    usize active_folder;
    usize active_msg;
    bool composing;
    string status;
    MailItem[3] messages;
    TextField search_input;
    TextArea composer;
}

pub mut Element* render(mut PostboxView* self, mut Cx* cx) {
    string[4] folders = ["Inbox", "Sent", "Drafts", "Trash"];

    // --- Pane 1: Folder sidebar ---
    mut Element* sidebar = ui.column().width(200.0).padding(12.0).gap(6.0);
    _ = sidebar.child(
        ui.row().gap(8.0).children([
            uic.icon(LucideIcon.Mail, 18.0),
            uic.heading("Postbox", 4),
        ])
    );
    _ = sidebar.child(
        uic.btn("Compose", Variant.Primary, Size.Sm)
            .full_width()
            .on_click_action(Action { kind: ACT_TOGGLE_COMPOSE })
    );
    for (i, name in folders) {
        mut Variant v = Variant.Ghost;
        if (i == self.active_folder) v = Variant.Secondary;
        _ = sidebar.child(
            uic.btn(name, v, Size.Sm)
                .full_width()
                .on_click_action(Action { kind: ACT_SELECT_FOLDER, data: i as u64 })
        );
    }

    // --- Pane 2: Message list ---
    mut Element* list_pane = ui.column().width(320.0).padding(12.0).gap(8.0);
    _ = list_pane.child(ui.text_input(&mut self.search_input).full_width());
    for (i in 0..self.messages.len) {
        MailItem* m = &self.messages[i];
        mut Element* row_head = ui.row().gap(6.0).children([
            uic.body_text(m.from),
            ui.spacer(),
        ]);
        if (m.unread) {
            _ = row_head.child(uic.badge("New", Tone.Accent));
        }
        _ = list_pane.child(
            uic.card()
                .padding(10.0)
                .on_click_action(Action { kind: ACT_SELECT_MSG, data: i as u64 })
                .child(ui.column().gap(4.0).children([
                    row_head,
                    uic.muted(m.subject),
                ]))
        );
    }

    // --- Pane 3: Reader or Composer ---
    mut Element* detail = ui.column().grow(1.0).padding(16.0).gap(12.0);
    if (self.composing) {
        _ = detail.child(uic.heading("New Message", 3));
        _ = detail.child(uic.text_area(&mut self.composer, 260.0));
        _ = detail.child(
            ui.row().gap(8.0).children([
                uic.btn("Send", Variant.Primary, Size.Md).on_click_action(Action { kind: ACT_SEND }),
                uic.btn("Cancel", Variant.Ghost, Size.Md).on_click_action(Action { kind: ACT_TOGGLE_COMPOSE }),
            ])
        );
    } else {
        MailItem* cur = &self.messages[self.active_msg];
        string meta = cx.fmt("From: {}", [fmt.s(cur.from)]);
        _ = detail.child(uic.heading(cur.subject, 3));
        _ = detail.child(uic.muted(meta));
        _ = detail.child(uic.card().padding(14.0).child(uic.body_text(cur.body)));
    }
    _ = detail.child(uic.muted(self.status));

    return ui.row().full_size().children([sidebar, list_pane, detail]);
}

pub void on_action(mut PostboxView* self, Action act, mut Cx* cx) {
    _ = cx;
    if (act.kind == ACT_SELECT_FOLDER) {
        self.active_folder = act.data as usize;
    } else if (act.kind == ACT_SELECT_MSG) {
        self.active_msg = act.data as usize;
        self.messages[self.active_msg].unread = false;
        self.composing = false;
    } else if (act.kind == ACT_TOGGLE_COMPOSE) {
        self.composing = !self.composing;
    } else if (act.kind == ACT_SEND) {
        self.composing = false;
        self.status = "Queued in Outbox";
    }
}

int main() {
    mut HeapAllocator heap = HeapAllocator {};
    mut PostboxView view = PostboxView {
        active_folder: 0,
        active_msg: 0,
        composing: false,
        status: "Connected",
        messages: [
            MailItem { from: "claire@studio.example", subject: "Café launch notes", body: "Meet at 3pm!", unread: true },
            MailItem { from: "ops@studio.example", subject: "Deploy complete", body: "v1.4 is live.", unread: false },
            MailItem { from: "billing@vendor.example", subject: "Invoice #402", body: "Attached PDF.", unread: false },
        ],
        search_input: TextField.create(&mut heap, "search"),
        composer: text_area.TextArea.create(&mut heap, "compose"),
    };
    defer view.search_input.destroy();
    defer view.composer.destroy();

    // Render one frame headlessly to verify layout, themes, and content.
    string html = ui.render_static_html(&mut view, uic.geist_dark(), "Postbox", 1280.0, 800.0, false);
    assert(str.contains(html, "Postbox"));
    assert(str.contains(html, "Café launch notes"));
    return 0;
}
```

### Keyboard shortcuts & theming

`uic` ships 10 built-in theme presets (`uic.geist_dark()`, `uic.geist_light()`, `uic.nord()`,
`uic.catppuccin_mocha()`, `uic.tokyo_night()`, etc.), and you can attach keyboard shortcuts to any
element with `.shortcut("Ctrl+N", Action { kind: ACT_TOGGLE_COMPOSE })`.

Next, let's see how this exact same `PostboxView` runs as **both** a native desktop window and a
browser-based webmail app ([One Codebase: Desktop & Web](guide:mail-client/running-as-desktop-and-web-app)).
