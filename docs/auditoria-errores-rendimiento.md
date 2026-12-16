# Auditoría de errores y rendimiento

Listado de posibles errores y mejoras de rendimiento detectados en ColorShot, ordenados por prioridad e impacto.

## Posibles errores a corregir

### Alta prioridad

- [x] **Panic al exportar si una figura queda fuera del borde derecho o inferior** (`crates/ui/src/editor/model.rs#L440-L445`): `Coverage::new` hace `clamp(x, image.width())` sin limitar antes `x` e `y` al tamaño de la imagen. Si una figura queda fuera del borde y se copia, guarda, fija o recorta, la aplicación se cierra por panic.
- [x] **Voltear una figura o recorte al arrastrar un tirador rompe la geometría** (`crates/ui/src/editor/edit.rs#L91-L107`): al cruzar la esquina opuesta en `Rect`, `Oval`, `Blur`, `Spotlight` o `Crop`, `Rect::from_two_pos` intercambia `min` y `max` mientras el índice del tirador sigue fijo, haciendo que el ancla salte y la figura colapse.
- [x] **El menú de vistas del selector de color (`Picker ⌄`) se cierra antes de aplicar el cambio** (`crates/ui/src/palettes.rs#L1371-L1436`): al hacer clic en una opción del menú desplegable, el detector de clics fuera del selector (`outside`) se dispara al presionar el botón y cierra `self.picker` antes de que se procese `.clicked()`.
- [x] **Guardado de capturas abortado al cerrar, editar o fijar la miniatura** (`apps/colorshot/src/windows.rs#L480-L486`, `apps/colorshot/src/windows.rs#L642-L674`): `PreviewApp` lanza el guardado en un hilo sin esperar su finalización al cerrar la ventana; en capturas grandes el proceso puede terminar a medias y perder o truncar el archivo.
- [x] **Sobrescritura silenciosa de capturas en el mismo segundo** (`crates/core/src/save.rs#L99-L111`, `crates/core/src/save.rs#L176-L185`): el nombre `SCR-%Y%m%d-%H%M%S.{ext}` solo tiene precisión de un segundo y sobrescribe sin comprobar si el archivo existe. También provoca colisiones en `temp_dir()` entre procesos simultáneos.
- [x] **Escritura no atómica y condiciones de carrera en `palettes.ron` y `settings.ron`** (`crates/core/src/palettes.rs#L88-L102`, `crates/core/src/settings.rs#L155-L169`, `crates/ui/src/palettes.rs#L429-L443`): se sobrescribe el archivo directamente sin temporal + `rename`. Si coincide una lectura durante la escritura, `load()` devuelve valores por defecto y el siguiente guardado puede borrar todas las paletas o ajustes; además `save_if_dirty` puede pisar cambios hechos desde Preferencias o en «Picked colors».
- [x] **Botón primario atascado en Wayland tras mover `Pin` o `Preview`** (`crates/ui/src/pin.rs#L107-L109`, `crates/ui/src/pin.rs#L188-L190`, `crates/ui/src/preview.rs#L162-L164`): llaman a `ViewportCommand::StartDrag` directamente sin `frame::grab`, por lo que `egui` no recibe el evento de soltar el botón al terminar el arrastre.

### Prioridad media

- [x] **Editar un texto con doble clic lo borra con `Esc` y divide el historial de `Undo`** (`crates/ui/src/editor/canvas.rs#L277-L287`, `crates/ui/src/editor/canvas.rs#L512-L538`): el texto se elimina al abrir la edición; cancelar con `Esc` no lo restaura y confirmar requiere dos `Ctrl+Z` para volver al estado previo.
- [x] **Copiar, Guardar y Fijar en la barra del editor ignoran el texto en edición** (`crates/ui/src/editor/toolbar.rs#L96-L115`): renderizan el documento sin llamar antes a `commit_text()`.
- [x] **`Delete`/`Backspace` borra la zona de recorte y la figura seleccionada a la vez** (`crates/ui/src/editor/mod.rs#L335-L359`): ambos bloques se evalúan en el mismo frame si hay zona activa y una figura seleccionada fuera de ella.
- [x] **Zona de recorte desplazada en OCR y sin limpiar tras `Resize` o `Revert`** (`crates/ui/src/editor/toolbar.rs#L292-L299`, `crates/ui/src/editor/info.rs#L275-L279`): si la zona sobresale por la izquierda o arriba, `selection_image` usa el ancho completo en vez de la intersección; además `self.crop` conserva las coordenadas anteriores al redimensionar o revertir.
- [x] **`Repeat Area Capture` recorta en coordenadas erróneas con monitores de distinta escala** (`apps/colorshot/src/flows.rs#L181`, `apps/colorshot/src/flows.rs#L231-L247`, `apps/colorshot/src/flows.rs#L485-L496`): guarda el rectángulo en la escala del monitor individual y luego lo aplica sin convertir sobre la captura completa del portal.
- [x] **Diálogos `zenity` bloquean el hilo de la UI en Preferencias** (`crates/ui/src/preferences.rs#L1573-L1581`): mientras el selector de archivos está abierto, la ventana deja de responder pings de Wayland y GNOME muestra el aviso de que no responde.
- [x] **Índices desincronizados en la ventana de paletas al borrar o duplicar colores** (`crates/ui/src/palettes.rs#L1154-L1184`): `self.shades` y el objetivo de `self.eyedropper` no se ajustan al eliminar o duplicar una columna.
- [x] **Escala HiDPI inconsistente en `Pin`** (`crates/ui/src/pin.rs#L114`, `crates/ui/src/pin.rs#L255`): mezcla píxeles físicos con puntos lógicos, por lo que en pantallas 200 % muestra «50%» en tamaño real y elegir «100%» duplica la ventana.
- [x] **Portapapeles en X11 y procesos zombi de `wl-copy`** (`crates/core/src/clipboard.rs#L27-L77`): en X11, `copy_png` descarta `arboard::Clipboard` sin esperar y vacía el portapapeles; en Wayland, un error al escribir en `wl-copy` deja el proceso hijo sin `wait()`.
- [x] **Colisión de archivo temporal al ejecutar OCR concurrente** (`crates/core/src/recognize.rs#L30-L58`): usa solo el PID (`colorshot-ocr-{pid}.png`), por lo que dos reconocimientos simultáneos en el editor se pisan y borran el archivo entre sí.
- [x] **Extensión de GNOME no detecta el selector en Wayland puro** (`extension/colorshot@wfelipe.com/extension.js#L41-L46`): `isSelector()` requiere `Meta.WindowType.DOCK` o `is_fullscreen() && is_above()`, pero en Wayland puro `is_above()` siempre es `false`.
- [x] **Hilo de tableta sobre `wl_display` ajeno sin cierre ordenado** (`crates/ui/src/tablet.rs#L99-L128`): el hilo `tablet` queda despachando sobre el `wl_display` de `winit` sin mecanismo de parada al cerrar la ventana.
- [x] **Posible panic por resta de `Instant` en `Scan`** (`crates/ui/src/scan.rs#L41`, `crates/ui/src/scan.rs#L59`): usar `saturating_duration_since` evita panics si `finish()` se llama en el mismo frame después de capturar `now`.
- [x] **Rutas con espacios sin comillas en atajos de GNOME e inicio automático** (`crates/core/src/hotkeys.rs#L101`, `crates/ui/src/preferences.rs#L1554-L1560`): si el binario o AppImage está en una carpeta con espacios, tanto los atajos globales como el `.desktop` de inicio automático fallan.

### Prioridad baja

- [x] **Botones `+`/`−` del panel de zoom desplazan la imagen al llegar al límite** (`crates/ui/src/editor/info.rs#L309-L313`): `self.pan` sigue multiplicándose por `factor` aunque `self.zoom` ya esté acotado.
- [x] **Confirmar texto con `Enter` en mitad de la línea deja un `\n`** (`crates/ui/src/editor/canvas.rs#L515-L521`): solo elimina `\n` si está al final; además `request_focus()` en cada frame bloquea otros campos de texto mientras está abierto.
- [x] **Posible panic en `blur::region` con rectángulo vacío y falta de `Drop`** (`crates/ui/src/blur.rs#L95-L122`): `clamp(0, w.min(h) / 2)` falla si el rectángulo es negativo (`Rect::NOTHING`) y `effect` no se destruye al soltar `Blur`.
- [x] **División por cero en `AreaSelector::color_ui` antes de configurar la superficie** (`crates/ui/src/area_selector.rs#L296-L309`): falta validar `physical.x > 0 && physical.y > 0`.
- [x] **Modificadores desfasados un frame en `Tablet::feed`** (`crates/ui/src/tablet.rs#L165-L172`): lee `ctx.input(|i| i.modifiers)` en lugar de `raw.modifiers`.
- [x] **Carrera breve al iniciar la instancia única** (`apps/colorshot/src/instance.rs#L23-L43`): si llega una orden justo entre adquirir el candado y abrir el socket, `send()` falla sin reintentar.

---

## Mejoras de rendimiento

### Alto impacto

- [x] **Cuadrícula de transparencia dibujada con miles de rectángulos por frame** (`crates/ui/src/theme.rs#L306-L328`): `paint_checker` emite ~7 200 rectángulos en 1080p (~28 800 en 4K) en cada frame del editor. Reemplazarlo por una textura repetida de 2×2 lo reduce a un solo quad.
- [x] **Óvalos y trazos a mano alzada generan miles de círculos por frame** (`crates/ui/src/editor/canvas.rs#L653-L666`, `crates/ui/src/editor/model.rs#L268-L280`): cada `Oval` grande calcula hasta 8 192 puntos por frame y `paint_shape` dibuja un `circle_filled` por cada punto además de la polilínea, saturando la CPU al teselar.
- [x] **Caché de `blur_cache` sin límite y recálculo completo al arrastrar** (`crates/ui/src/editor/canvas.rs#L454-L471`): cada posición del ratón al mover o redimensionar un `Blur` inserta una entrada nueva que nunca se limpia hasta hacer crop/resize, acumulando RAM y provocando tirones.
- [x] **Texturas de deslizadores recalculadas y subidas a GPU en cada frame en Paletas** (`crates/ui/src/palettes.rs#L1509-L1536`, `crates/ui/src/palettes.rs#L1661`): `Picker::tracks` no cachea `(view, channels)` y sube 3–4 texturas por frame; además `fit()` se recalcula en cada deslizador aunque los canales no cambien.
- [x] **Doble o triple codificación PNG en cada captura** (`apps/colorshot/src/flows.rs#L502-L546`): se codifica `image` por separado para guardar en disco, copiar al portapapeles y escribir `last.png`, en lugar de reutilizar los bytes PNG ya generados.
- [x] **Bloqueo del hilo de UI al copiar/guardar/cerrar el editor y render inútil con `EscAction::Nothing`** (`apps/colorshot/src/windows.rs#L1287-L1335`): `Copy`, `Save` y `Close` ejecutan codificación y `wl-copy` en el hilo principal; además `Close` renderiza el documento completo aunque `esc_action` sea `Nothing`.

### Impacto medio

- [x] **Clonación de `self.doc.shapes` en cada frame y al mover el puntero** (`crates/ui/src/editor/canvas.rs#L150-L160`, `crates/ui/src/editor/canvas.rs#L290-L296`, `crates/ui/src/editor/canvas.rs#L406-L414`): clona todas las figuras en cada frame para pintar y otra vez en cada hover solo para elegir el icono del cursor.
- [x] **Lecturas y escrituras de disco por frame en Preferencias, Bienvenida y Paletas** (`crates/ui/src/preferences.rs#L183-L187`, `crates/ui/src/preferences.rs#L398`, `crates/ui/src/preferences.rs#L763-L765`, `crates/ui/src/palettes.rs#L446-L455`): `temp_usage()` recorre `temp_dir()` en cada frame, `autostart` hace `stat()` en cada frame, los deslizadores guardan `settings.ron` en cada píxel del arrastre y `PaletteWindow` lee `settings.ron` cada 600 ms aunque esté inactiva.
- [x] **Viewports X11 innecesarios al abrir la miniatura con monitor conocido** (`apps/colorshot/src/windows.rs#L609-L640`): `PreviewApp` crea y destruye overlays transparentes en todos los monitores incluso cuando `self.target` ya está definido.
- [x] **Clones innecesarios de `RgbaImage` completos** (`crates/core/src/save.rs#L131`, `apps/colorshot/src/windows.rs#L476`, `apps/colorshot/src/windows.rs#L659`, `apps/colorshot/src/windows.rs#L703`): copias enteras de buffers de 30–60 MB en `Format::Auto`, `PreviewApp` y `run_scan` evitables con `Arc<RgbaImage>` o conversión directa.
- [x] **Captura secuencial por monitor y copia completa innecesaria en el cuentagotas** (`apps/colorshot/src/flows.rs#L241-L246`, `apps/colorshot/src/flows.rs#L328-L346`): captura cada monitor uno tras otro abriendo una conexión D-Bus nueva por monitor y siempre duplica el buffer con `crop()`.

### Impacto bajo

- [x] **Repintado a 60 FPS durante todo el aviso del editor** (`crates/ui/src/editor/mod.rs#L297-L299`): basta con programar el repintado cuando empieza el desvanecimiento en los últimos 0,3 s.
- [x] **Compresión PNG lenta para temporales de OCR y `tesseract --list-langs` repetido** (`crates/core/src/recognize.rs#L45`, `crates/core/src/recognize.rs#L114-L122`): se puede usar codificación rápida para el temporal y cachear los idiomas disponibles.
- [x] **Precalentamiento de `preview` sin cancelación al cancelar rápido** (`apps/colorshot/src/flows.rs#L103-L111`, `apps/colorshot/src/flows.rs#L144-L151`): si se cancela antes de 150 ms, `Warm::drop` espera igualmente y lanza el proceso solo para matarlo.
