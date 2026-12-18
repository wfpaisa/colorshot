//! Icono de la app con su menú; cada entrada envía una orden a la instancia. En GNOME lo
//! dibuja GnomeKit (`colorshot_core::panel`); si no puede, queda la bandeja SNI, que necesita
//! la extensión AppIndicator.
use colorshot_core::command::Command;
use colorshot_core::i18n::{self, t};
use colorshot_core::settings::Settings;
use ksni::{
    MenuItem, TrayMethods,
    menu::{StandardItem, SubMenu},
};
use std::sync::mpsc::Sender;

struct Tray {
    commands: Sender<Command>,
    // Color de los iconos del menú según el tema del escritorio.
    tint: [u8; 3],
}

// El menú de GNOME Shell sigue la preferencia clara u oscura del escritorio.
fn menu_tint() -> [u8; 3] {
    let dark = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "color-scheme"])
        .output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("dark"));
    if dark { [255; 3] } else { [40; 3] }
}

impl Tray {
    fn item(&self, label: &str, icon: &str, command: Command) -> MenuItem<Self> {
        StandardItem {
            icon_data: crate::icons::png(icon, self.tint).unwrap_or_default(),
            ..item(label, command)
        }
        .into()
    }

    // El icono `icon` si existe; si no, el glifo de Phosphor.
    fn glyph_item(&self, label: &str, icon: &str, glyph: &str, command: Command) -> MenuItem<Self> {
        StandardItem {
            icon_data: crate::icons::png(icon, self.tint)
                .or_else(|| crate::icons::glyph_png(glyph, self.tint))
                .unwrap_or_default(),
            ..item(label, command)
        }
        .into()
    }
}

/// Tiempo para que GNOME Shell cierre el menú con su animación.
const MENU_CLOSE: std::time::Duration = std::time::Duration::from_millis(400);

/// Envía la orden de una entrada del menú. El menú tarda en cerrarse: capturar enseguida lo
/// deja en la imagen.
fn from_menu(commands: &Sender<Command>, command: Command) {
    let captures = matches!(
        command,
        Command::Full
            | Command::Area
            | Command::Window
            | Command::Ocr
            | Command::Color
            | Command::Repeat
    );
    let commands = commands.clone();
    std::thread::spawn(move || {
        if captures {
            std::thread::sleep(MENU_CLOSE);
        }
        let _ = commands.send(command);
    });
}

fn item(label: &str, command: Command) -> StandardItem<Tray> {
    StandardItem {
        label: label.into(),
        activate: Box::new(move |t: &mut Tray| from_menu(&t.commands, command.clone())),
        ..Default::default()
    }
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        "colorshot".into()
    }
    fn title(&self) -> String {
        "colorshot".into()
    }
    fn icon_name(&self) -> String {
        // Con nombre, AppIndicator ignora el pixmap.
        if crate::icons::load("16-menu-colorshot").is_some() {
            String::new()
        } else {
            "applets-screenshooter".into()
        }
    }
    // El icono propio si está instalado; si no, el del tema.
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        crate::icons::load("16-menu-colorshot")
            .map(|image| {
                // ksni espera ARGB32 en orden de red.
                let data = image
                    .pixels()
                    .flat_map(|p| [p[3], p[0], p[1], p[2]])
                    .collect();
                vec![ksni::Icon {
                    width: image.width() as i32,
                    height: image.height() as i32,
                    data,
                }]
            })
            .unwrap_or_default()
    }
    // Clic en el icono = captura de zona, la acción más usada.
    fn activate(&mut self, _: i32, _: i32) {
        let _ = self.commands.send(Command::Area);
    }
    fn menu(&self) -> Vec<MenuItem<Self>> {
        vec![
            self.item(t("Capture Screen"), "16-menu-screen", Command::Full),
            self.item(t("Capture Area"), "16-menu-area", Command::Area),
            self.item(t("Capture Window"), "16-menu-window", Command::Window),
            self.item(t("Read Text / QR"), "16-menu-ocr", Command::Ocr),
            // Cuentagotas propio en `assets/icons/menu`; sin él, el de Phosphor.
            self.glyph_item(
                t("Pick Color"),
                "16-menu-color",
                egui_phosphor::regular::EYEDROPPER,
                Command::Color,
            ),
            self.glyph_item(
                t("Color Palettes"),
                "16-menu-palette",
                egui_phosphor::regular::PALETTE,
                Command::Palettes,
            ),
            SubMenu {
                label: t("More").into(),
                icon_data: crate::icons::png("16-menu-more", self.tint).unwrap_or_default(),
                submenu: vec![
                    self.item(
                        t("Repeat Area Capture"),
                        "lib-tool-28-repeat",
                        Command::Repeat,
                    ),
                    self.item(t("Capture in 3 seconds"), "16-menu-timer", Command::Delayed),
                    MenuItem::Separator,
                    self.glyph_item(
                        t("Default Folder"),
                        "16-menu-folder",
                        egui_phosphor::regular::FOLDER_OPEN,
                        Command::Folder,
                    ),
                    self.glyph_item(
                        t("Edit Last"),
                        "16-menu-last",
                        egui_phosphor::regular::PENCIL_SIMPLE,
                        Command::Last,
                    ),
                    MenuItem::Separator,
                    self.glyph_item(
                        t("Welcome Guide"),
                        "16-menu-welcome",
                        egui_phosphor::regular::HAND_WAVING,
                        Command::Welcome,
                    ),
                ],
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            self.item(t("Preferences…"), "16-settings", Command::Preferences),
            self.glyph_item(
                t("Quit"),
                "16-menu-quit",
                egui_phosphor::regular::POWER,
                Command::Quit,
            ),
        ]
    }
}

/// Comprueba la conexión propia con el bus de sesión. Al cerrar sesión se reinicia el bus
/// (el socket sigue en la misma ruta) y la conexión vieja queda rota.
async fn bus_alive(bus: &zbus::Connection) -> bool {
    bus.call_method(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        Some("org.freedesktop.DBus.Peer"),
        "Ping",
        &(),
    )
    .await
    .is_ok()
}

/// Si alguien muestra iconos SNI (la extensión AppIndicator en GNOME).
async fn sni_host(bus: Option<&zbus::Connection>) -> bool {
    let Some(bus) = bus else { return false };
    let Ok(dbus) = zbus::fdo::DBusProxy::new(bus).await else {
        return false;
    };
    dbus.name_has_owner("org.kde.StatusNotifierWatcher".try_into().unwrap())
        .await
        .unwrap_or(false)
}

/// Cada cuánto se vuelve a probar GnomeKit mientras se usa la bandeja.
const RETRY: std::time::Duration = std::time::Duration::from_secs(30);

/// Publica el icono. Al iniciar sesión la instancia suele arrancar antes que GnomeKit o la
/// extensión AppIndicator: el icono aparece cuando alguno está listo, sin rendirse al primer
/// fallo, y vuelve a GnomeKit cuando este aparece o se permite.
pub fn spawn(runtime: &tokio::runtime::Handle, commands: Sender<Command>) {
    let (language_tx, mut language) = tokio::sync::watch::channel(());
    let quit = commands.clone();
    runtime.spawn(async move {
        let bus = zbus::Connection::session().await.ok();
        // Preferencias corre en otro proceso: el menú se rehace cuando cambia el idioma.
        let mut current = Settings::load().language;
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            // Al cerrar sesión GNOME reinicia el bus de sesión, pero este proceso puede
            // sobrevivir sin icono y bloquear el del nuevo inicio: se cierra para dejarle sitio.
            if let Some(bus) = &bus
                && !bus_alive(bus).await
            {
                log::warn!("Tray lost its D-Bus session; quitting");
                let _ = quit.send(Command::Quit);
                return;
            }
            let now = Settings::load().language;
            if now != current {
                current = now;
                i18n::set(now);
                language_tx.send_replace(());
            }
        }
    });
    runtime.spawn(async move {
        let bus = zbus::Connection::session().await.ok();
        let mut sni: Option<ksni::Handle<Tray>> = None;
        // El permiso se pide una sola vez, y solo si no hay otra forma de ver el icono: sin
        // él ColorShot quedaría sin icono ni menú.
        let mut asked = false;
        loop {
            let ask = !asked && !sni_host(bus.as_ref()).await;
            asked |= ask;
            if let Some(client) = colorshot_core::panel::connect(ask).await {
                if let Some(handle) = sni.take() {
                    handle.shutdown().await;
                }
                let shown = colorshot_core::panel::show(&client, &mut language, |command, menu| {
                    if menu {
                        from_menu(&commands, command);
                    } else {
                        let _ = commands.send(command);
                    }
                })
                .await;
                if let Err(error) = shown {
                    log::warn!("GnomeKit refused ColorShot's icon: {error}");
                } else {
                    // Un idioma nuevo lo vuelve a registrar; una pausa breve evita dar vueltas
                    // si GnomeKit se reinicia.
                    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                    continue;
                }
            }
            if sni.is_none() {
                match (Tray {
                    commands: commands.clone(),
                    tint: menu_tint(),
                })
                .assume_sni_available(true)
                .spawn()
                .await
                {
                    Ok(handle) => sni = Some(handle),
                    Err(error) => log::warn!("Tray unavailable: {error}"),
                }
            }
            tokio::select! {
                _ = tokio::time::sleep(RETRY) => {}
                changed = language.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    if let Some(handle) = &sni {
                        handle.update(|_| {}).await;
                    }
                }
            }
        }
    });
}
