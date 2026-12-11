//! Package guides: guided tutorials for compiler-bundled packages (such as `gpu`), stored under
//! `guides/<pkg>/` at the repository root and compiled into the binary so `vex docs` includes them.
//! Links of the form `[text](guide:<pkg>/<lesson>)` or `(guide:<pkg>/<lesson>/<section>)` point into them.

/// One lesson inside a package guide.
pub struct GuideLesson {
    /// URL slug (`getting-started`), used in `guide:<pkg>/<slug>` links and page anchors.
    pub slug: &'static str,
    /// Source file name under `guides/<pkg>/`.
    pub file: &'static str,
    /// The lesson's Markdown; its first line is `# Title`.
    pub markdown: &'static str,
}

impl GuideLesson {
    /// The lesson title (its `# ` heading).
    pub fn title(&self) -> &'static str {
        self.markdown.lines().next().and_then(|l| l.strip_prefix("# ")).unwrap_or(self.slug)
    }
}

/// A guided tutorial for one package or stack (e.g. `gpu`, `web`, `mail-client`).
pub struct Guide {
    /// URL slug (`gpu`, `web`, `mail-client`).
    pub slug: &'static str,
    /// Bundled Vex packages enabled when compiling snippets in this guide.
    pub packages: &'static [&'static str],
    /// Human-readable guide title (`GPU & 3D Graphics`).
    pub title: &'static str,
    /// Short one-line summary for the home page.
    pub summary: &'static str,
    /// Ordered lessons of this guide.
    pub lessons: &'static [GuideLesson],
}

macro_rules! guide_lessons {
    ($pkg:literal, [$(($slug:literal, $file:literal)),* $(,)?]) => {
        &[$(GuideLesson {
            slug: $slug,
            file: $file,
            markdown: include_str!(concat!("../../guides/", $pkg, "/", $file)),
        }),*]
    };
}

/// Every package guide, in display order (`guide_lessons_are_listed` checks this matches `guides/`).
pub const GUIDES: &[Guide] = &[
    Guide {
        slug: "gpu",
        packages: &["gpu"],
        title: "GPU & 3D Graphics",
        summary: "Learn 3D graphics, shaders, compute, and hardware raytracing from scratch with the gpu package.",
        lessons: guide_lessons!("gpu", [
            ("getting-started", "01-getting-started.md"),
            ("windows-and-input", "02-windows-and-input.md"),
            ("the-graphics-pipeline", "03-the-graphics-pipeline.md"),
            ("hello-triangle", "04-hello-triangle.md"),
            ("uniforms-and-push-constants", "05-uniforms-and-push-constants.md"),
            ("coordinate-spaces-and-3d-cameras", "06-coordinate-spaces-and-3d-cameras.md"),
            ("textures-and-samplers", "07-textures-and-samplers.md"),
            ("lighting-and-materials", "08-lighting-and-materials.md"),
            ("compute-shaders", "09-compute-shaders.md"),
            ("hardware-raytracing", "10-hardware-raytracing.md"),
            ("advanced-rendering", "11-advanced-rendering.md"),
            ("frames-in-flight-and-tooling", "12-frames-in-flight-and-tooling.md"),
        ]),
    },
    Guide {
        slug: "web",
        packages: &["web"],
        title: "Fullstack Web (WishBox)",
        summary: "Build a complete fullstack wishlist & gift-coordination web app from scratch with auth, admin accounts, and SSR.",
        lessons: guide_lessons!("web", [
            ("how-the-web-works", "01-how-the-web-works.md"),
            ("routing-and-json", "02-routing-and-json.md"),
            ("storing-data-with-tables", "03-storing-data-with-tables.md"),
            ("hiding-secrets-from-the-owner", "04-hiding-secrets-from-the-owner.md"),
            ("authentication-and-passwords", "05-authentication-and-passwords.md"),
            ("middleware-and-security", "06-middleware-and-security.md"),
            ("admin-accounts-and-roles", "07-admin-accounts-and-roles.md"),
            ("ssr-pages-and-hydration", "08-ssr-pages-and-hydration.md"),
            ("running-and-observing", "09-running-and-observing.md"),
            ("clustering-and-deploying-with-vexd", "10-clustering-and-deploying-with-vexd.md"),
            ("realtime-and-scaling-out", "11-realtime-and-scaling-out.md"),
        ]),
    },
    Guide {
        slug: "mail-client",
        packages: &["app", "mail"],
        title: "Desktop & Web Mail Client (Postbox)",
        summary: "Grow a working mail app step by step from a single-file three-pane UI to a structured multi-module desktop and webmail client with IMAP/JMAP/SMTP, offline cache, recovery, OS integration, licensing, and self-updating.",
        lessons: guide_lessons!("mail-client", [
            ("first-working-ui", "01-first-working-ui.md"),
            ("splitting-data-from-ui", "02-splitting-data-from-ui.md"),
            ("parsing-real-emails", "03-parsing-real-emails.md"),
            ("fetching-mail-imap-and-jmap", "04-fetching-mail-imap-and-jmap.md"),
            ("sending-mail-with-smtp", "05-sending-mail-with-smtp.md"),
            ("settings-and-offline-cache", "06-settings-and-offline-cache.md"),
            ("draft-recovery-logs-and-crashes", "07-draft-recovery-logs-and-crashes.md"),
            ("os-integration", "08-os-integration.md"),
            ("licensing-and-self-updates", "09-licensing-and-self-updates.md"),
            ("wiring-and-shipping", "10-wiring-and-shipping.md"),
        ]),
    },
];

/// Anchor of a package guide lesson page (`guide:<pkg>/<slug>`).
pub fn guide_anchor(guide_slug: &str, lesson_slug: &str) -> String {
    format!("guide:{guide_slug}/{lesson_slug}")
}
