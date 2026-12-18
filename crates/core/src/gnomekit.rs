//! Area and point selection through GnomeKit, the shared GNOME Shell extension.
//!
//! GnomeKit only says **where** the user pointed; the pixels come from the desktop's
//! Screenshot portal, with its own consent. The selection is mapped into the portal's capture
//! with the monitor layout read before the selection, and the capture is refused, never
//! cropped with a guess, when that layout is missing or changed meanwhile
//! (see `docs/gnomekit.md`).
//!
//! Every function returns [`KitError::Unavailable`] when GnomeKit cannot do the job at all
//! (not installed, an older version, permission denied), so the caller can use another path.
use crate::capture::{self, Capture, CaptureError, Rect};
use crate::palettes::Rgb;
use futures_util::{FutureExt, StreamExt};
use gnomekit::capture::{CaptureMap, LayoutGuard, point_color};
use gnomekit::{
    Capability, Client, Event, Events, Monitor, ProviderInfo, SelectOptions, SelectionCursor,
    SelectionMode, SelectionOutcome, SelectionResult, Status,
};
use std::time::Duration;

/// Both capabilities are needed: the selection, and the monitor layout to map it.
const NEEDED: [Capability; 2] = [Capability::PointerSelect, Capability::WindowsOverlay];
/// GnomeKit answers at once when it runs; a missing service fails even faster.
const CONNECT: Duration = Duration::from_secs(2);
/// The user reads and answers GNOME Shell's permission dialog.
const ASK: Duration = Duration::from_secs(120);
/// A selection ends by itself after 30 s; this only guards against a lost signal.
const SELECT: Duration = Duration::from_secs(40);
/// The color lens at its largest magnification, as in ColorShot's own picker.
const LENS: u32 = 8;

#[derive(Debug, thiserror::Error)]
pub enum KitError {
    /// GnomeKit cannot do it here; another path may.
    #[error("GnomeKit is not available: {0}")]
    Unavailable(String),
    /// The user selected something but no trustworthy capture can be made of it.
    #[error("{0}")]
    Refused(String),
    #[error(transparent)]
    Capture(#[from] CaptureError),
}

fn unavailable(error: impl std::fmt::Display) -> KitError {
    KitError::Unavailable(error.to_string())
}

/// An area the user selected, cut from a portal capture.
pub struct Area {
    pub capture: Capture,
    /// The area in the pixels of the full capture.
    pub rect: Rect,
    /// Size of the full capture.
    pub full: (u32, u32),
    /// Every pixel is one of the screen's own; `false` on a monitor whose scale is lower than
    /// the largest one, which the portal upscales.
    pub exact: bool,
}

/// A color the user picked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picked {
    /// Read from the capture: the point has exactly one color there.
    Capture(Rgb),
    /// The capture had no single color for the point, so GNOME's own picker chose it.
    Portal(Rgb),
}

impl Picked {
    pub fn rgb(self) -> Rgb {
        match self {
            Self::Capture(rgb) | Self::Portal(rgb) => rgb,
        }
    }
}

/// Lets the user drag an area with GnomeKit's selector and returns it cut from the portal's
/// capture; `None` when they cancel.
pub async fn select_area() -> Result<Option<Area>, KitError> {
    let client = session().await?;
    let options = SelectOptions {
        mode: Some(SelectionMode::Area),
        cursor: Some(SelectionCursor::Crosshair),
        magnifier: true,
        ..SelectOptions::default()
    };
    let Some(chosen) = choose(&client, &options).await? else {
        return Ok(None);
    };
    let capture = capture::portal_full().await?;
    let r = chosen.result;
    let map = chosen.check(&client, &capture).await?;
    let cut = map
        .rect(r.x, r.y, r.width, r.height)
        .map_err(|e| KitError::Refused(format!("The selected area cannot be captured: {e}")))?;
    let rect = Rect {
        x: cut.x,
        y: cut.y,
        w: cut.width,
        h: cut.height,
    };
    let full = capture.image.dimensions();
    log::info!(
        "gnomekit: area {rect:?} of {full:?}{}",
        if cut.exact { "" } else { " (resampled)" }
    );
    Ok(Some(Area {
        capture: Capture {
            image: capture.crop(rect),
        },
        rect,
        full,
        exact: cut.exact,
    }))
}

/// Lets the user point at a pixel with GnomeKit's lens and reads its color from the portal's
/// capture; when the capture has no single color for it (a resampled monitor, or a point
/// across two physical pixels at a fractional scale), GNOME's own picker chooses instead of a
/// guess. `None` when they cancel.
pub async fn pick_point() -> Result<Option<Picked>, KitError> {
    let client = session().await?;
    let options = SelectOptions {
        mode: Some(SelectionMode::Point),
        cursor: Some(SelectionCursor::None),
        magnifier: true,
        magnification: Some(LENS),
        ..SelectOptions::default()
    };
    let Some(chosen) = choose(&client, &options).await? else {
        return Ok(None);
    };
    let capture = capture::portal_full().await?;
    let point = chosen.result;
    let map = chosen.check(&client, &capture).await?;
    let image = &capture.image;
    let color = point_color(&map, |x, y| image.get_pixel(x, y).0, point.x, point.y)
        .map_err(|e| KitError::Refused(format!("The point cannot be captured: {e}")))?;
    if let Some([r, g, b, _]) = color {
        return Ok(Some(Picked::Capture([r, g, b])));
    }
    log::info!("gnomekit: no single color at the point; using the portal picker");
    Ok(portal_pick().await?.map(Picked::Portal))
}

/// GNOME's own color picker through the Screenshot portal; `None` when cancelled.
pub async fn portal_pick() -> Result<Option<Rgb>, CaptureError> {
    let response = match ashpd::desktop::Color::pick()
        .send()
        .await
        .and_then(|request| request.response())
    {
        Ok(color) => color,
        Err(ashpd::Error::Response(ashpd::desktop::ResponseError::Cancelled)) => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let channel = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    Ok(Some([
        channel(response.red()),
        channel(response.green()),
        channel(response.blue()),
    ]))
}

/// What this provider lacks for ColorShot, if anything.
fn missing(info: &ProviderInfo) -> Option<String> {
    if let Some(capability) = NEEDED.iter().find(|c| !info.offers(c)) {
        return Some(format!("it does not offer {}", capability.as_str()));
    }
    // Without the layout a selection cannot be placed in a capture.
    (!info.has_feature("monitor-layout")).then(|| "it gives no monitor layout".into())
}

/// What a permission status means for ColorShot.
#[derive(Debug, PartialEq, Eq)]
enum Access {
    Allowed,
    /// These capabilities still need the user's decision.
    Ask(Vec<Capability>),
    Denied,
}

fn access(status: &gnomekit::StatusMap) -> Access {
    let of = |c: &Capability| status.get(c).cloned().unwrap_or(Status::Unsupported);
    if NEEDED
        .iter()
        .any(|c| of(c) != Status::Allowed && of(c) != Status::Undecided)
    {
        return Access::Denied;
    }
    let undecided: Vec<Capability> = NEEDED
        .iter()
        .filter(|c| of(c) == Status::Undecided)
        .cloned()
        .collect();
    if undecided.is_empty() {
        Access::Allowed
    } else {
        Access::Ask(undecided)
    }
}

/// A connection with both permissions. The user asked for a capture, so this is the moment
/// GnomeKit's documentation asks apps to request access; a denial is respected (another path
/// is used) and never asked again on this connection.
async fn session() -> Result<Client, KitError> {
    let connect = async {
        let client = Client::connect().await?;
        let info = client.provider_info().await?;
        let status = client.status(&NEEDED).await?;
        Ok::<_, gnomekit::Error>((client, info, status))
    };
    let (client, info, status) = tokio::time::timeout(CONNECT, connect)
        .await
        .map_err(|_| unavailable("no answer"))?
        .map_err(unavailable)?;
    if let Some(reason) = missing(&info) {
        return Err(KitError::Unavailable(reason));
    }
    match access(&status) {
        Access::Allowed => Ok(client),
        Access::Denied => Err(unavailable("access denied")),
        Access::Ask(undecided) => {
            let asked = async { client.request(&undecided).await?.finished().await };
            let result = tokio::time::timeout(ASK, asked)
                .await
                .map_err(|_| unavailable("the permission request was not answered"))?
                .map_err(unavailable)?;
            let mut status = status;
            status.extend(result.status);
            match access(&status) {
                Access::Allowed => Ok(client),
                _ => Err(unavailable("access not granted")),
            }
        }
    }
}

/// A finished selection and what is needed to trust a capture taken after it.
struct Chosen {
    result: SelectionResult,
    layout: Vec<Monitor>,
    guard: LayoutGuard,
    events: Events,
    changes: u64,
}

impl Chosen {
    /// Fails unless the monitors are what they were before the selection and the capture is
    /// the whole desktop at one scale.
    async fn check(mut self, client: &Client, capture: &Capture) -> Result<CaptureMap, KitError> {
        while let Some(Some(event)) = self.events.next().now_or_never() {
            if matches!(event, Event::MonitorsChanged) {
                self.changes += 1;
            }
        }
        let after = client
            .monitor_layout()
            .await
            .map_err(|e| KitError::Refused(format!("The monitor layout is unavailable: {e}")))?;
        let (width, height) = capture.image.dimensions();
        map_capture(
            &self.guard,
            &self.layout,
            &after,
            self.changes,
            (width, height),
        )
    }
}

/// The pure part of [`Chosen::check`].
fn map_capture(
    guard: &LayoutGuard,
    before: &[Monitor],
    after: &[Monitor],
    changes: u64,
    size: (u32, u32),
) -> Result<CaptureMap, KitError> {
    guard.check(after, changes).map_err(|_| {
        KitError::Refused("The monitors changed during the capture; try again".into())
    })?;
    CaptureMap::new(before, size.0, size.1).map_err(|e| {
        KitError::Refused(format!(
            "The capture does not match the monitor layout ({e})"
        ))
    })
}

/// Shows the selector and waits for its end; `None` when cancelled or timed out.
async fn choose(client: &Client, options: &SelectOptions) -> Result<Option<Chosen>, KitError> {
    // Listen before the layout is read, so no change is missed in between.
    let mut events = client.events().await.map_err(unavailable)?;
    let layout = client.monitor_layout().await.map_err(unavailable)?;
    let guard = LayoutGuard::new(&layout, 0).map_err(unavailable)?;
    let selection = client.select(options).await.map_err(|e| match e.code() {
        // Another selection or a system dialog holds the screen: a second selector of ours
        // would only fight it.
        Some(gnomekit::ErrorCode::Busy) => {
            KitError::Refused("Another selection is in progress".into())
        }
        _ => unavailable(e),
    })?;
    let id = selection.id().clone();
    let mut changes = 0;
    let wait = async {
        while let Some(event) = events.next().await {
            match event {
                Event::MonitorsChanged => changes += 1,
                Event::ProviderChanged { available: false } => {
                    return Err(KitError::Refused(
                        "GnomeKit stopped during the selection".into(),
                    ));
                }
                Event::SelectionFinished {
                    selection,
                    outcome,
                    result,
                } if selection == id => {
                    return match outcome {
                        SelectionOutcome::Selected => result
                            .map(Some)
                            .ok_or_else(|| KitError::Refused("The selection was empty".into())),
                        SelectionOutcome::Revoked => {
                            Err(KitError::Refused("Access to GnomeKit was revoked".into()))
                        }
                        _ => Ok(None),
                    };
                }
                _ => {}
            }
        }
        Err(KitError::Refused(
            "GnomeKit stopped during the selection".into(),
        ))
    };
    let result = match tokio::time::timeout(SELECT, wait).await {
        Ok(result) => result?,
        Err(_) => {
            let _ = selection.cancel().await;
            None
        }
    };
    Ok(result.map(|result| Chosen {
        result,
        layout,
        guard,
        events,
        changes,
    }))
}

// The capture mapping itself (scales, rotations, layout changes, sizes) is GnomeKit's
// `capture` module and is tested there; `Monitor` can only be built by the SDK.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn needs_selection_and_layout() {
        let mut info = ProviderInfo::default();
        assert!(missing(&info).is_some());
        info.capabilities = vec![Capability::PointerSelect];
        assert_eq!(
            missing(&info).as_deref(),
            Some("it does not offer windows.overlay")
        );
        info.capabilities = NEEDED.to_vec();
        assert_eq!(
            missing(&info).as_deref(),
            Some("it gives no monitor layout")
        );
        info.features.push("monitor-layout".into());
        assert_eq!(missing(&info), None);
    }

    #[test]
    fn access_asks_only_for_undecided_capabilities() {
        let status = |a: Status, b: Status| {
            gnomekit::StatusMap::from([
                (Capability::PointerSelect, a),
                (Capability::WindowsOverlay, b),
            ])
        };
        assert_eq!(
            access(&status(Status::Allowed, Status::Allowed)),
            Access::Allowed
        );
        assert_eq!(
            access(&status(Status::Allowed, Status::Undecided)),
            Access::Ask(vec![Capability::WindowsOverlay])
        );
        assert_eq!(
            access(&status(Status::Undecided, Status::Undecided)),
            Access::Ask(NEEDED.to_vec())
        );
        // One denial or revocation is enough to use another path; nothing is asked again.
        assert_eq!(
            access(&status(Status::Undecided, Status::Denied)),
            Access::Denied
        );
        assert_eq!(
            access(&status(Status::Allowed, Status::Unsupported)),
            Access::Denied
        );
        assert_eq!(access(&gnomekit::StatusMap::new()), Access::Denied);
    }

    #[test]
    fn picked_colors_keep_their_value() {
        assert_eq!(Picked::Capture([1, 2, 3]).rgb(), [1, 2, 3]);
        assert_eq!(Picked::Portal([4, 5, 6]).rgb(), [4, 5, 6]);
    }
}
