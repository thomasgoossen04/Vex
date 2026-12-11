# Part 1: Your First Working Mail UI

The best way to build a large Vex application is the same way Git was built: **get a real, working
version running first**, then split and expand it one capability at a time. Don't create twelve
empty directories on day one — earn each module when the code actually asks for it.

Over this 10-part series, you will grow **Postbox** from a single-file desktop prototype into a
complete, production-ready desktop and web mail client with real IMAP/JMAP/SMTP, offline caching,
crash-safe draft recovery, `mailto:`/`.eml` OS integration, licensing, and signed self-updates.

In **Part 1**, we get a clickable three-pane mail UI on screen right away using mock messages.

---

## 1. Create the project

Start with the smallest possible `vmm` layout — just a manifest and one source file:

```text
postbox/
├── vmm.toml
└── src/
    └── main.vx
```

Create `vmm.toml`:

```toml
[package]
name = "postbox"
version = "0.1.0"
vex_packages = ["app", "mail"]
```

`app` transitively includes `ui`, `uic`, `gpu`, `signed`, `license`, and `update`, so those two
entries are the only dependencies Postbox will ever need.

---

## 2. How `ui.View` works in 30 seconds

Instead of manually mutating widgets when state changes, a Vex UI has two functions on a state
struct:

1. **`render(&mut self, &mut cx)`** — returns the element tree for the current frame. Every layout
   node is allocated from `cx`'s per-frame arena and freed automatically at frame end.
2. **`on_action(&mut self, act, &mut cx)`** — receives integer `Action { kind, data }` events from
   clicks or keyboard shortcuts and updates your struct fields.

Only long-lived text buffers (`TextField`, `TextArea`) live on the struct and need `defer .destroy()`.

---

## 3. Build the three-pane UI in `src/main.vx`

Drop this into `src/main.vx`. It builds a sidebar with folders, a message list with unread badges
and a search box, a reading pane, and a working **Compose** view (`Ctrl+N`):

```vex
module postbox;

import std.core.*;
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

    // Pane 1: Folder sidebar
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
            .shortcut("Ctrl+N", Action { kind: ACT_TOGGLE_COMPOSE })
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

    // Pane 2: Message list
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

    // Pane 3: Reader or Composer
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
        status: "Ready",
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

    // Verify the UI renders cleanly headlessly (useful in automated tests).
    string html = ui.render_static_html(&mut view, uic.geist_dark(), "Postbox", 1280.0, 800.0, false);
    assert(str.contains(html, "Postbox"));
    assert(str.contains(html, "Café launch notes"));
    return 0;
}
```

To open the interactive native desktop window with `vmm run`, replace the `render_static_html`
check at the bottom of `main()` with:

```vex ignore
mut ui.AppConfig cfg = ui.AppConfig.default("Postbox");
cfg.theme = some(uic.geist_dark());
_ = ui.run(&mut view, cfg);
```

Run `vmm run` and you have a real GPU-accelerated (or software-fallback) window where you can click
between messages, mark them read, and toggle the composer with **Compose** or `Ctrl+N`.

---

## Architecture note: start with one file

Right now `src/main.vx` is ~140 lines and does everything. That is **good** for v0.1: you can see
the entire app at a glance and iterate in seconds.

In [Part 2: Splitting Data, State & UI Modules](guide:mail-client/splitting-data-from-ui), we'll
feel the first real pinch — adding search, folder filtering, theme persistence, and web support —
and do our first clean module split.
