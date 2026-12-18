//! Icono de ColorShot en la barra superior de GNOME a través de GnomeKit.
//!
//! GnomeKit dibuja el icono y su menú en GNOME Shell sin la extensión AppIndicator; ColorShot
//! solo recibe qué eligió el usuario. Cuando GnomeKit no está, no ofrece el icono o el usuario
//! no lo permitió, la bandeja SNI de `colorshot-ui` se encarga (ver `docs/gnomekit.md`).
use crate::command::Command;
use crate::i18n::t;
use futures_util::StreamExt;
use gnomekit::{Capability, Client, Event, IndicatorActions, IndicatorProperties, Status};
use std::time::Duration;
use tokio::sync::watch;

/// Icono simbólico instalado en el tema hicolor (`assets/colorshot-symbolic.svg`).
const ICON: &str = "colorshot-symbolic";
/// GnomeKit admite hasta ocho entradas, sin separadores ni submenús: las de «More» de la
/// bandeja quedan fuera, y el clic central repite la última zona.
pub const MENU: [(Command, &str); 8] = [
    (Command::Full, "Capture Screen"),
    (Command::Area, "Capture Area"),
    (Command::Window, "Capture Window"),
    (Command::Ocr, "Read Text / QR"),
    (Command::Color, "Pick Color"),
    (Command::Palettes, "Color Palettes"),
    (Command::Preferences, "Preferences…"),
    (Command::Quit, "Quit"),
];
/// GnomeKit responde enseguida cuando corre; si no está, falla aún antes.
const CONNECT: Duration = Duration::from_secs(2);
/// El usuario lee y responde el diálogo de permiso de GNOME Shell.
const ASK: Duration = Duration::from_secs(120);

/// Una conexión con GnomeKit que puede mostrar el icono, o `None` si no puede. Con `ask`
/// muestra el diálogo de permiso cuando el usuario aún no decidió; una negativa se respeta.
pub async fn connect(ask: bool) -> Option<Client> {
    let attempt = async {
        let client = Client::connect().await?;
        let info = client.provider_info().await?;
        let status = client.status(&[Capability::PanelIndicators]).await?;
        Ok::<_, gnomekit::Error>((client, info, status))
    };
    let (client, info, status) = match tokio::time::timeout(CONNECT, attempt).await {
        Ok(Ok(found)) => found,
        Ok(Err(error)) => {
            log::debug!("gnomekit: no top bar icon: {error}");
            return None;
        }
        Err(_) => return None,
    };
    // Sin menú no habría cómo llegar a Preferencias ni a Salir: mejor la bandeja.
    if !info.offers(&Capability::PanelIndicators) || !info.has_feature("indicator-actions") {
        return None;
    }
    match status.get(&Capability::PanelIndicators) {
        Some(Status::Allowed) => Some(client),
        Some(Status::Undecided) if ask => {
            let asked = async {
                client
                    .request(&[Capability::PanelIndicators])
                    .await?
                    .finished()
                    .await
            };
            match tokio::time::timeout(ASK, asked).await {
                Ok(Ok(result))
                    if result.status.get(&Capability::PanelIndicators)
                        == Some(&Status::Allowed) =>
                {
                    Some(client)
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// La orden de la entrada `menu:N` del menú.
fn menu_command(action: &str) -> Option<Command> {
    let index: usize = action.strip_prefix("menu:")?.parse().ok()?;
    MENU.get(index).map(|(command, _)| command.clone())
}

/// Muestra el icono hasta que GnomeKit lo quite (permiso revocado, GnomeKit reiniciado) o
/// cambie el idioma (`language`), porque las etiquetas del menú quedan fijas al registrarlo.
/// `send` recibe cada orden y si vino del menú, que tarda en cerrarse.
pub async fn show(
    client: &Client,
    language: &mut watch::Receiver<()>,
    send: impl Fn(Command, bool),
) -> Result<(), gnomekit::Error> {
    // Suscribirse antes de registrar para no perder ningún clic.
    let mut events = client.events().await?;
    let actions = IndicatorActions {
        menu: MENU.iter().map(|(_, label)| t(label).to_owned()).collect(),
        middle: true,
        scroll: false,
    };
    let properties = IndicatorProperties::new(ICON, "ColorShot");
    let indicator = client
        .register_indicator_with_actions("colorshot", &properties, &actions)
        .await?;
    log::info!("ColorShot's icon is in the top bar through GnomeKit");
    let id = indicator.id().clone();
    language.borrow_and_update();
    loop {
        tokio::select! {
            event = events.next() => match event {
                // Clic en el icono = captura de zona, como en la bandeja.
                Some(Event::Click(click)) if click.indicator == id => send(Command::Area, false),
                Some(Event::IndicatorAction { indicator, action, .. }) if indicator == id => {
                    if action == "middle" {
                        send(Command::Repeat, false);
                    } else if let Some(command) = menu_command(&action) {
                        send(command, true);
                    }
                }
                Some(Event::PermissionsChanged(changes))
                    if changes
                        .get(&Capability::PanelIndicators)
                        .is_some_and(|status| *status != Status::Allowed) => break,
                Some(Event::ProviderChanged { .. }) | None => break,
                Some(_) => {}
            },
            // Idioma nuevo, o la bandeja se cerró: se vuelve a registrar o se termina.
            _ = language.changed() => break,
        }
    }
    let _ = indicator.remove().await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_menu_cabe_y_cada_entrada_tiene_su_orden() {
        assert!(MENU.len() <= 8);
        for (index, (command, _)) in MENU.iter().enumerate() {
            assert_eq!(
                menu_command(&format!("menu:{index}")).as_ref(),
                Some(command)
            );
        }
        assert_eq!(menu_command("menu:8"), None);
        assert_eq!(menu_command("middle"), None);
    }
}
