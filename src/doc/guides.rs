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
        summary: "Build a native desktop and webmail client from scratch: email protocols, MIME, three-pane uic UI, offline cache, recovery, shell integration, licensing, self-updating, and shipping.",
        lessons: guide_lessons!("mail-client", [
            ("how-email-actually-works", "01-how-email-actually-works.md"),
            ("parsing-addresses-and-mime", "02-parsing-addresses-and-mime.md"),
            ("reading-mail-with-imap-and-jmap", "03-reading-mail-with-imap-and-jmap.md"),
            ("composing-and-sending-with-smtp", "04-composing-and-sending-with-smtp.md"),
            ("building-the-mail-ui-with-uic", "05-building-the-mail-ui-with-uic.md"),
            ("running-as-desktop-and-web-app", "06-running-as-desktop-and-web-app.md"),
            ("paths-settings-and-offline-cache", "07-paths-settings-and-offline-cache.md"),
            ("draft-recovery-crash-reports-and-logging", "08-draft-recovery-crash-reports-and-logging.md"),
            ("single-instance-and-os-shell-integration", "09-single-instance-and-os-shell-integration.md"),
            ("licensing-trials-and-entitlements", "10-licensing-trials-and-entitlements.md"),
            ("self-updating-safely", "11-self-updating-safely.md"),
            ("wiring-it-together-and-shipping", "12-wiring-it-together-and-shipping.md"),
        ]),
    },
];

/// Anchor of a package guide lesson page (`guide:<pkg>/<slug>`).
pub fn guide_anchor(guide_slug: &str, lesson_slug: &str) -> String {
    format!("guide:{guide_slug}/{lesson_slug}")
}
