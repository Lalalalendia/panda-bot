use super::*;
use crate::Viewer;
use panda_core::{Environment, Profile, Scope};

fn endpoint() -> Endpoint {
    Endpoint {
        scope: Scope {
            profile: Profile::Tor,
            environment: Environment::Test,
        },
        bot_id: NonZeroU64::MIN,
    }
}

fn event(name: &str, mime: &str, size: u64) -> Update {
    let payload = r#"{"update_id":7,"message":{"date":100,"message_id":1,"chat":{"type":"private","id":9},"from":{"id":9,"is_bot":false},"document":{"file_id":"fixture_file","file_name":"FILENAME","mime_type":"MIMETYPE","file_size":SIZE}}}"#;
    Update {
        id: 7,
        payload: payload
            .replace("FILENAME", name)
            .replace("MIMETYPE", mime)
            .replace("SIZE", &size.to_string())
            .into_bytes(),
    }
}

struct Tor {
    context: Context,
    owner: bool,
    max_bytes: u64,
    revoked: bool,
    grants: usize,
    staged: Option<Format>,
}

impl Tor {
    fn new() -> Self {
        Self {
            context: Context {
                request: Request {
                    endpoint: endpoint(),
                    actor: 9,
                    update: 7,
                },
                viewer: Viewer::Bound {
                    binding_revision: NonZeroU64::MIN,
                },
                policy_revision: NonZeroU64::MIN,
            },
            owner: true,
            max_bytes: 20_000_000,
            revoked: false,
            grants: 0,
            staged: None,
        }
    }
}

impl Authority for Tor {
    fn grant(&mut self, _: Request) -> Result<Grant, Error> {
        self.grants += 1;
        Ok(Grant {
            context: self.context,
            book_id: 11,
            selection_revision: NonZeroU64::MIN,
            book_revision: NonZeroU64::MIN,
            owner: self.owner,
            expires_at: 150,
            max_bytes: self.max_bytes,
        })
    }

    fn stage_preview(&mut self, request: &Preflight) -> Result<(), Error> {
        if self.revoked || request.context != self.context {
            return Err(Error::Denied);
        }
        assert_eq!(request.book_id, 11);
        assert_eq!(request.expires_at, 150);
        assert_eq!(request.declared_bytes, 50);
        self.staged = Some(request.format);
        Ok(())
    }
}

#[test]
fn accepted_metadata_is_preview_only_and_limited_by_tor() -> Result<(), Error> {
    for (name, mime, format) in [
        ("главы.TXT", "text/plain", Format::Txt),
        ("главы.md", "text/markdown", Format::Markdown),
        (
            "главы.docx",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            Format::Docx,
        ),
        ("главы.zip", "application/zip", Format::Zip),
    ] {
        let mut tor = Tor::new();
        prepare(endpoint(), &event(name, mime, 50), &mut tor, || 110)?;
        assert_eq!(tor.staged, Some(format));
    }
    let mut tor = Tor::new();
    tor.max_bytes = 49;
    assert_eq!(
        prepare(
            endpoint(),
            &event("a.txt", "text/plain", 50),
            &mut tor,
            || 110
        ),
        Err(Error::Invalid)
    );
    assert!(tor.staged.is_none());
    Ok(())
}

#[test]
fn unsafe_metadata_and_nonoriginal_documents_are_rejected_before_authority() {
    let mut tor = Tor::new();
    for (name, mime, bytes) in [
        ("../a.txt", "text/plain", 50),
        ("a/b.txt", "text/plain", 50),
        ("a.exe", "application/octet-stream", 50),
        ("a.txt", "application/zip", 50),
        ("a.txt", "text/plain", 0),
        ("a.txt", "text/plain", MAX_DECLARED_BYTES + 1),
    ] {
        assert!(prepare(endpoint(), &event(name, mime, bytes), &mut tor, || 110).is_err());
    }
    for (from, to) in [
        ("private", "group"),
        ("fixture_file", "https://foreign.example/file"),
        ("false", "true"),
        ("\"document\":", "\"caption\":\"publish_now\",\"document\":"),
        ("\"document\":", "\"forward_origin\":{},\"document\":"),
        (
            "\"document\":",
            "\"media_group_id\":\"album\",\"document\":",
        ),
    ] {
        let mut update = event("a.txt", "text/plain", 50);
        update.payload = String::from_utf8_lossy(&update.payload)
            .replace(from, to)
            .into_bytes();
        assert!(prepare(endpoint(), &update, &mut tor, || 110).is_err());
    }
    assert_eq!(tor.grants, 0);
    assert!(tor.staged.is_none());
}

#[test]
fn owner_selection_and_revision_are_fenced_before_staging() {
    for case in 0..4 {
        let mut tor = Tor::new();
        match case {
            0 => tor.owner = false,
            1 => tor.context.viewer = Viewer::Guest,
            2 => tor.context.request.actor = 10,
            _ => tor.revoked = true,
        }
        assert!(prepare(
            endpoint(),
            &event("a.txt", "text/plain", 50),
            &mut tor,
            || 110
        )
        .is_err());
        assert!(tor.staged.is_none());
    }
    let mut tor = Tor::new();
    assert_eq!(
        prepare(
            endpoint(),
            &event("a.txt", "text/plain", 50),
            &mut tor,
            || 400
        ),
        Err(Error::Stale)
    );
    assert_eq!(tor.grants, 0);
}
