//! GitHub's release feed over HTTP (Swift `UpdateInstaller.latestRelease`/`releaseHistory`).
//!
//! The request goes through [`Http`], one GET at a time. The app uses [`LiveHttp`] (ureq); tests
//! use [`RecordedHttp`], which answers from recorded GitHub responses and keeps every request, so no
//! test reaches GitHub. Each request carries two headers: `User-Agent: Cornermark/<version>` (only
//! the app's name and version) and GitHub's JSON `Accept`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cornermark_core::update::{AppRelease, AppVersion, ReleaseEntry};
use cornermark_l10n::tr_args;

use cornermark_updater::{Installer, Version};

use super::{StagedUpdate, UpdateError, UpdateService};

/// The release feeds (Swift `UpdateInstaller.feed` and `historyFeed`).
pub const LATEST_URL: &str = "https://api.github.com/repos/emretfn/cornermark/releases/latest";
pub const HISTORY_URL: &str = "https://api.github.com/repos/emretfn/cornermark/releases?per_page=20";
/// Where a release's assets download from; each release's updater manifest is
/// `<this>/v<version>/latest.json`, so the update installed is the one the feed announced.
pub const RELEASE_DOWNLOADS: &str = "https://github.com/emretfn/cornermark/releases/download";

/// The minisign public key the release assets are signed with (base64 of the `.pub` file), set
/// when the release is built (`CORNERMARK_UPDATER_PUBKEY`, see the port notes' "Maintainer setup").
/// A build without it installs no update; it says it cannot check that an update is genuine.
pub const UPDATER_PUBKEY: &str = match option_env!("CORNERMARK_UPDATER_PUBKEY") {
    Some(key) => key,
    None => "",
};

/// One GET: the URL and every header the app sets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub url: String,
    pub headers: Vec<(String, String)>,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub body: Vec<u8>,
}

/// Sends a GET. `Err` carries why it never got an answer (offline, timed out), in words.
pub trait Http: Send + Sync {
    fn get(&self, request: &Request) -> Result<Response, String>;
}

/// The User-Agent: the app's name and version, nothing else (Swift `Cornermark/<version>`).
pub fn user_agent(version: Option<AppVersion>) -> String {
    format!("Cornermark/{}", version.map_or_else(|| "unknown".to_owned(), |v| v.to_string()))
}

/// The feed of one repository's releases, read through `http`.
pub struct Feed {
    http: Arc<dyn Http>,
    current: Option<AppVersion>,
    latest_url: String,
    history_url: String,
    /// Debug builds also trust `http://127.0.0.1` (a local fake release for end-to-end runs).
    allow_local: bool,
    /// Installs what the feed finds; none when the app cannot update itself (not in a bundle).
    installer: Option<Arc<Installer>>,
    /// The updater manifest's URL instead of the release's own (tests, debug end-to-end runs).
    manifest_url: Option<String>,
}

impl Feed {
    /// GitHub's feeds through `http`, for an app at version `current`.
    pub fn new(http: Arc<dyn Http>, current: Option<AppVersion>) -> Feed {
        Feed {
            http,
            current,
            latest_url: LATEST_URL.to_owned(),
            history_url: HISTORY_URL.to_owned(),
            allow_local: false,
            installer: None,
            manifest_url: None,
        }
    }

    /// Installs through `installer`; `manifest_url` replaces each release's own manifest URL.
    pub fn with_installer(mut self, installer: Installer, manifest_url: Option<String>) -> Feed {
        self.installer = Some(Arc::new(installer));
        self.manifest_url = manifest_url;
        self
    }

    /// The updater manifest of `release`.
    pub fn manifest_url(&self, release: &AppRelease) -> String {
        self.manifest_url.clone().unwrap_or_else(|| format!("{RELEASE_DOWNLOADS}/v{}/latest.json", release.version))
    }

    /// Other feed URLs: a local server in tests and in debug end-to-end runs.
    pub fn with_urls(mut self, latest: impl Into<String>, history: impl Into<String>, allow_local: bool) -> Feed {
        self.latest_url = latest.into();
        self.history_url = history.into();
        self.allow_local = allow_local;
        self
    }

    /// The running app's feed: GitHub over [`LiveHttp`], installing over the running app. Debug
    /// builds take `CORNERMARK_UPDATE_FEED` / `CORNERMARK_RELEASES_FEED` when they are trusted URLs
    /// (Swift), and `CORNERMARK_UPDATE_MANIFEST` for the updater manifest.
    pub fn live(current: Option<AppVersion>) -> Feed {
        let ua = user_agent(current);
        let mut feed = Feed::new(Arc::new(LiveHttp::new(&ua)), current);
        if let Some(v) = current {
            feed.installer = Installer::for_running_app(Version::new(v.major, v.minor, v.patch), UPDATER_PUBKEY, &ua).map(Arc::new);
        }
        if cfg!(debug_assertions) {
            feed.allow_local = true;
            let pick = |name: &str| std::env::var(name).ok().filter(|u| AppRelease::is_trusted(u, true));
            if let Some(u) = pick("CORNERMARK_UPDATE_FEED") {
                feed.latest_url = u;
            }
            if let Some(u) = pick("CORNERMARK_RELEASES_FEED") {
                feed.history_url = u;
            }
            feed.manifest_url = pick("CORNERMARK_UPDATE_MANIFEST");
        }
        feed
    }

    fn request(&self, url: &str) -> Request {
        Request {
            url: url.to_owned(),
            headers: vec![("User-Agent".into(), user_agent(self.current)), ("Accept".into(), "application/vnd.github+json".into())],
        }
    }

    fn get(&self, url: &str) -> Result<Response, UpdateError> {
        self.http.get(&self.request(url)).map_err(UpdateError::Network)
    }
}

fn answered(status: u16) -> UpdateError {
    UpdateError::Network(tr_args("GitHub answered {status}.", &[("status", i64::from(status).into())]))
}

impl UpdateService for Feed {
    fn current_version(&self) -> Option<AppVersion> {
        self.current
    }

    fn latest_release(&self) -> Result<Option<AppRelease>, UpdateError> {
        let response = self.get(&self.latest_url)?;
        match response.status {
            // No release yet.
            404 => Ok(None),
            200 => AppRelease::parse(&response.body, self.allow_local).map(Some).map_err(|_| UpdateError::BadResponse),
            status => Err(answered(status)),
        }
    }

    fn release_history(&self) -> Result<Vec<ReleaseEntry>, UpdateError> {
        let response = self.get(&self.history_url)?;
        match response.status {
            200 => ReleaseEntry::parse_list(&response.body).map_err(|_| UpdateError::BadResponse),
            status => Err(answered(status)),
        }
    }

    fn stage(&self, release: &AppRelease) -> Result<StagedUpdate, UpdateError> {
        // As Swift: a release whose DMG is not uploaded yet has nothing to install.
        if release.dmg_url.is_none() {
            return Err(UpdateError::NoDownload);
        }
        let installer = self.installer.as_ref().ok_or(UpdateError::SelfNotReleaseSigned)?;
        let v = release.version;
        let staged = installer.stage(&self.manifest_url(release), &Version::new(v.major, v.minor, v.patch))?;
        Ok(StagedUpdate { release: release.clone(), staged: Some(staged) })
    }

    fn install_and_relaunch(&self, staged: StagedUpdate) -> Result<(), UpdateError> {
        let installer = self.installer.as_ref().ok_or(UpdateError::SelfNotReleaseSigned)?;
        installer.install(staged.staged.ok_or(UpdateError::NoDownload)?)?;
        installer.relaunch(std::process::id())?;
        Ok(())
    }
}

/// The real network: ureq with rustls, 20 s per request (Swift `timeoutIntervalForRequest`). It
/// sends the request's own headers; ureq adds only `Host` and the connection headers HTTP needs.
pub struct LiveHttp {
    agent: ureq::Agent,
}

impl LiveHttp {
    pub fn new(user_agent: &str) -> LiveHttp {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(20)))
            .http_status_as_error(false)
            .user_agent(ureq::config::AutoHeaderValue::Provided(Arc::new(user_agent.to_owned())))
            .accept(ureq::config::AutoHeaderValue::None)
            .build()
            .into();
        LiveHttp { agent }
    }
}

impl Http for LiveHttp {
    fn get(&self, request: &Request) -> Result<Response, String> {
        let mut call = self.agent.get(&request.url);
        for (name, value) in &request.headers {
            call = call.header(name, value);
        }
        let mut response = call.call().map_err(|e| e.to_string())?;
        let status = response.status().as_u16();
        let body = response.body_mut().with_config().limit(8 * 1024 * 1024).read_to_vec().map_err(|e| e.to_string())?;
        Ok(Response { status, body })
    }
}

/// Answers from recorded responses by URL and keeps every request (tests). A URL with no
/// recording fails as if offline.
#[derive(Default)]
pub struct RecordedHttp {
    routes: Mutex<HashMap<String, Result<Response, String>>>,
    requests: Mutex<Vec<Request>>,
    delay: Mutex<Duration>,
}

impl RecordedHttp {
    pub fn new() -> Arc<RecordedHttp> {
        Arc::new(RecordedHttp::default())
    }

    /// Answers `url` with `status` and `body` from now on.
    pub fn answer(&self, url: &str, status: u16, body: impl Into<Vec<u8>>) {
        self.routes.lock().unwrap_or_else(|e| e.into_inner()).insert(url.to_owned(), Ok(Response { status, body: body.into() }));
    }

    /// `url` fails with `why`, as a request that got no answer.
    pub fn fail(&self, url: &str, why: &str) {
        self.routes.lock().unwrap_or_else(|e| e.into_inner()).insert(url.to_owned(), Err(why.to_owned()));
    }

    /// Each answer waits this long first, as a slow network would.
    pub fn delay(&self, delay: Duration) {
        *self.delay.lock().unwrap_or_else(|e| e.into_inner()) = delay;
    }

    /// Every request so far, in order.
    pub fn requests(&self) -> Vec<Request> {
        self.requests.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

impl Http for RecordedHttp {
    fn get(&self, request: &Request) -> Result<Response, String> {
        self.requests.lock().unwrap_or_else(|e| e.into_inner()).push(request.clone());
        let delay = *self.delay.lock().unwrap_or_else(|e| e.into_inner());
        if !delay.is_zero() {
            std::thread::sleep(delay);
        }
        self.routes.lock().unwrap_or_else(|e| e.into_inner()).get(&request.url).cloned().unwrap_or_else(|| Err("offline".to_owned()))
    }
}
