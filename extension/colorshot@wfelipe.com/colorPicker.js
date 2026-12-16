import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import Shell from 'gi://Shell';
import St from 'gi://St';
import GLib from 'gi://GLib';
import {Overlay, beside, clamp, cursor, panelStyle} from './selector.js';

const SIDE = 135;
const WIDTH = 159;
const HEIGHT = 243;
const ZOOM_Y = 224;
const ZOOM_X = [35, 124];
const surface = 'background-color: rgba(21,23,30,0.97); ' +
    'border: 1px solid rgba(255,255,255,0.25); box-shadow: 0 3px 10px rgba(0,0,0,0.34);';
// Margen para la lupa más ancha, incluso al desplazarse con las flechas.
const TILE = 128;
const STEPS = [15, 9, 5];
const arrows = new Map([
    [Clutter.KEY_Left, [-1, 0]], [Clutter.KEY_Right, [1, 0]],
    [Clutter.KEY_Up, [0, -1]], [Clutter.KEY_Down, [0, 1]],
]);

export class ColorPicker extends Overlay {
    kept = [];
    zoom = 0;
    scroll = 0;

    open() {
        // Durante la captura solo se ve el cursor del sistema. La mira y el
        // indicador se pintan después, para que nunca alteren el color leído.
        return super.open(async () => {
            const [content, scale] = await new Shell.Screenshot().screenshot_stage_to_content();
            if (!this.actor)
                return;
            this.actor.set_content(content);
            this.scale = scale;
            this.texture = content.get_texture();
            this.cols = this.texture.get_width();
            this.rows = this.texture.get_height();
            this.sx = this.cols / this.width;
            this.sy = this.rows / this.height;
        });
    }

    close() {
        this.stopApproach();
        this.stopWaiting();
        super.close();
    }

    waitAt(x, y) {
        this.position = `X ${x}  Y ${y}`;
        beside(this.waitLabel, x, y, 144, 26);
        if (this.waitTimer)
            return;
        // Sin destellos al cruzar bloques cuando la lectura dura un solo cuadro.
        let step = 0;
        this.waitTimer = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 100, () => {
            this.card.hide();
            this.waitLabel.text = `${this.position}  ${['●··', '·●·', '··●', '·●·'][step++ % 4]}`;
            this.waitLabel.show();
            return GLib.SOURCE_CONTINUE;
        });
    }

    stopWaiting() {
        if (this.waitTimer) {
            GLib.Source.remove(this.waitTimer);
            this.waitTimer = 0;
            this.waitLabel.hide();
        }
    }

    // composite_to_stream codifica un PNG. Conservar el escritorio en la GPU y
    // leer únicamente un bloque alrededor del puntero evita codificarlo entero.
    async readTile(x, y) {
        const w = Math.min(TILE, this.cols), h = Math.min(TILE, this.rows);
        const left = clamp(x - TILE / 2, 0, this.cols - w);
        const top = clamp(y - TILE / 2, 0, this.rows - h);
        const stream = Gio.MemoryOutputStream.new_resizable();
        try {
            const image = await Shell.Screenshot.composite_to_stream(
                this.texture, left, top, w, h, this.scale, null, 0, 0, 1, stream);
            return {left, top, w, h, pixels: image.get_pixels(),
                stride: image.rowstride, channels: image.n_channels};
        } finally {
            stream.close(null);
        }
    }

    covers(x, y) {
        if (!this.tile)
            return false;
        const {left, top, w, h} = this.tile;
        const radius = Math.floor(STEPS[0] / 2);
        return left <= Math.max(0, x - radius) && top <= Math.max(0, y - radius) &&
            left + w > Math.min(this.cols - 1, x + radius) &&
            top + h > Math.min(this.rows - 1, y + radius);
    }

    setup() {
        this.waitLabel = new St.Label({
            visible: false, style: panelStyle + 'font-size: 11px; padding: 4px 8px;',
        });
        this.actor.add_child(this.waitLabel);
        this.card = new St.Widget({width: WIDTH, height: HEIGHT});
        this.card.hide();
        this.actor.add_child(this.card);

        const lens = new St.Widget({
            x: 7, width: 145, height: 145, style: surface + 'border-radius: 73px;',
        });
        this.card.add_child(lens);
        this.grid = new St.DrawingArea({x: 12, y: 5, width: SIDE, height: SIDE});
        this.grid.connect('repaint', area => this.paint(area));
        this.card.add_child(this.grid);

        this.card.add_child(new St.Widget({
            y: 153, width: WIDTH, height: HEIGHT - 153, style: surface + 'border-radius: 16px;',
        }));
        this.swatch = new St.Widget({x: 12, y: 165, width: 34, height: 34});
        this.card.add_child(this.swatch);
        this.hex = new St.Label({
            x: 56, y: 160, style: 'color: #fafbff; font: bold 17px monospace;',
        });
        this.card.add_child(this.hex);
        this.coords = new St.Label({
            x: 56, y: 185, style: 'color: #bcc3d1; font: 10px monospace;',
        });
        this.card.add_child(this.coords);
        this.count = new St.Label({
            visible: false, x: 115, y: 5,
            style: surface + 'border-radius: 12px; padding: 4px 8px; color: white; font: bold 11px monospace;',
        });
        this.card.add_child(this.count);

        const label = (x, text, size) => {
            const child = new St.Label({
                text, x_align: Clutter.ActorAlign.CENTER, y_align: Clutter.ActorAlign.CENTER,
                style: `font: bold ${size}px monospace; color: #fafbff;`,
            });
            const width = size === 11 ? 40 : 30;
            const bin = new St.Bin({x: x - width / 2, y: ZOOM_Y - 11, width, height: 22, child});
            this.card.add_child(bin);
            return bin;
        };
        this.zoomButtons = [label(ZOOM_X[0], '−', 16), label(ZOOM_X[1], '+', 16)];
        this.zoomValue = label(80, '', 11).get_child();
        this.updateZoom();
    }

    updateZoom(delta = 0) {
        this.zoom = clamp(this.zoom + delta, 0, STEPS.length - 1);
        this.zoomValue.text = `${SIDE / STEPS[this.zoom]}×`;
        this.zoomButtons.forEach((button, i) => {
            const disabled = this.zoom === i * (STEPS.length - 1);
            const active = this.hoverZoom === i && !disabled;
            button.opacity = disabled ? 90 : 255;
            button.style = 'border-radius: 8px; background-color: ' +
                (active ? '#39668b;' : 'rgba(255,255,255,0.12);');
        });
        if (delta && this.tile)
            this.grid.queue_repaint();
    }

    stopApproach() {
        if (this.approachTimer) {
            GLib.Source.remove(this.approachTimer);
            this.approachTimer = 0;
        }
    }

    // Después de una pausa se puede ir directamente a los controles sin que
    // la lupa persiga el ratón. Fuera de ese trayecto vuelve a seguirlo.
    overControls(x, y, slow) {
        const dx = x - this.card.x, dy = y - this.card.y;
        const inBar = this.card.visible && dx >= 0 && dx < WIDTH && dy >= 205 && dy < HEIGHT;
        this.stopApproach();
        const [ax, ay] = this.last;
        const vx = this.card.x + WIDTH / 2 - ax, vy = this.card.y + ZOOM_Y - ay;
        const distance = Math.hypot(vx, vy);
        const progress = ((x - ax) * vx + (y - ay) * vy) / distance;
        const offset = Math.abs((x - ax) * vy - (y - ay) * vx) / distance;
        const approach = !slow && this.card.visible && !this.inBar &&
            GLib.get_monotonic_time() - this.lastMove > 250000 &&
            progress > 0 && progress < distance && offset <= 3 + progress * 65 / distance;
        const active = inBar || approach;
        // Si se detiene antes de llegar, el usuario está apuntando a otro píxel.
        if (approach && !inBar) {
            this.approachTimer = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 180, () => {
                this.approachTimer = 0;
                this.controlsActive = false;
                cursor(this.actor, 'NONE');
                this.point(x, y);
                return GLib.SOURCE_REMOVE;
            });
        }
        this.inBar = inBar;
        const hover = inBar ? ZOOM_X.findIndex(cx => Math.abs(dx - cx) <= 19) : -1;
        if (hover !== this.hoverZoom) {
            this.hoverZoom = hover;
            this.updateZoom();
        }
        if (active !== this.controlsActive) {
            this.controlsActive = active;
            cursor(this.actor, active ? 'DEFAULT' : 'NONE');
        }
        return active;
    }

    point(x, y, slow = false) {
        if (slow && this.last) {
            this.x += (x - this.last[0]) * this.sx / 4;
            this.y += (y - this.last[1]) * this.sy / 4;
        } else {
            this.x = x * this.sx;
            this.y = y * this.sy;
        }
        this.lastMove = GLib.get_monotonic_time();
        this.last = [x, y];
        this.refresh();
    }

    refresh() {
        this.x = clamp(this.x, 0, this.cols - 1);
        this.y = clamp(this.y, 0, this.rows - 1);
        const x = Math.floor(this.x), y = Math.floor(this.y);
        const px = Math.floor(x / this.sx), py = Math.floor(y / this.sy);
        super.point(px, py);
        beside(this.card, px, py, WIDTH, HEIGHT);
        if (!this.covers(x, y)) {
            this.waitAt(px, py);
            // Solo una lectura en curso. Al terminar, usar la posición más reciente.
            if (!this.loading) {
                this.loading = true;
                this.readTile(x, y).then(tile => {
                    if (!this.actor)
                        return;
                    this.loading = false;
                    this.tile = tile;
                    this.refresh();
                }).catch(error => {
                    console.error(error);
                    this.cancel();
                });
            }
            return;
        }
        this.stopWaiting();
        const {pixels, stride, channels, left, top} = this.tile;
        const index = (y - top) * stride + (x - left) * channels;
        const rgb = pixels.subarray(index, index + 3);
        this.sampleX = x;
        this.sampleY = y;
        this.card.show();
        this.hex.text = '#' + Array.from(rgb, v => v.toString(16).padStart(2, '0')).join('').toUpperCase();
        this.swatch.style = `background-color: ${this.hex.text}; border-radius: 10px; border: 1px solid rgba(255,255,255,0.45);`;
        this.coords.text = `X ${px}  Y ${py}`;
        this.grid.queue_repaint();
        if (this.pending) {
            const action = this.pending;
            this.pending = null;
            action();
        }
    }

    confirm(resolve, keep = false) {
        const action = () => {
            if (!keep) {
                resolve(this.hex.text);
                return;
            }
            this.kept.push(this.hex.text);
            this.count.show();
            this.count.text = `+${this.kept.length}`;
        };
        if (this.covers(Math.floor(this.x), Math.floor(this.y)))
            action();
        else
            this.pending = action;
    }

    paint(area) {
        const cr = area.get_context();
        const {pixels: p, stride, channels, left, top} = this.tile;
        const n = STEPS[this.zoom], half = Math.floor(n / 2), size = SIDE / n;
        cr.arc(SIDE / 2, SIDE / 2, SIDE / 2, 0, 2 * Math.PI);
        cr.clip();
        for (let row = 0; row < n; row++) {
            const y = this.sampleY + row - half;
            for (let col = 0; col < n; col++) {
                const x = this.sampleX + col - half;
                if (x < 0 || y < 0 || x >= this.cols || y >= this.rows)
                    continue;
                const i = (y - top) * stride + (x - left) * channels;
                cr.setSourceRGB(p[i] / 255, p[i + 1] / 255, p[i + 2] / 255);
                cr.rectangle(col * size, row * size, size, size);
                cr.fill();
            }
        }
        // Trazar cada línea una sola vez para mantener un contraste uniforme.
        const grid = offset => {
            for (let i = 1; i < n; i++) {
                const v = i * size + offset;
                cr.moveTo(0, v);
                cr.lineTo(SIDE, v);
                cr.moveTo(v, 0);
                cr.lineTo(v, SIDE);
            }
            cr.stroke();
        };
        cr.setLineWidth(1);
        cr.setSourceRGBA(0.1, 0.12, 0.16, 0.20);
        grid(0.5);
        cr.setSourceRGBA(1, 1, 1, 0.09);
        grid(-0.5);
        cr.save();
        cr.translate(SIDE / 2, SIDE / 2);
        for (let i = 0; i < 4; i++) {
            cr.moveTo(0, -SIDE / 2);
            cr.lineTo(0, -SIDE / 2 + 7);
            cr.rotate(Math.PI / 2);
        }
        cr.setSourceRGBA(0, 0, 0, 0.6);
        cr.setLineWidth(3);
        cr.strokePreserve();
        cr.setSourceRGB(1, 1, 1);
        cr.setLineWidth(1);
        cr.stroke();
        cr.restore();
        cr.rectangle(half * size, half * size, size, size);
        cr.setSourceRGB(0, 0, 0);
        cr.setLineWidth(4);
        cr.strokePreserve();
        cr.setSourceRGB(1, 1, 1);
        cr.setLineWidth(2);
        cr.stroke();
        cr.$dispose();
    }

    handle(event, resolve) {
        const E = Clutter.EventType;
        if (!this.last || this.pending) {
            if (event.type() === E.KEY_PRESS && event.get_key_symbol() === Clutter.KEY_Escape)
                this.cancel();
            return;
        }
        if ([E.MOTION, E.BUTTON_PRESS, E.BUTTON_RELEASE].includes(event.type())) {
            const [x, y] = event.get_coords();
            const active = this.overControls(x, y, event.get_state() & Clutter.ModifierType.SHIFT_MASK);
            if (event.type() === E.BUTTON_PRESS) {
                this.zoomPress = this.inBar ? this.hoverZoom : null;
                return;
            }
            if (event.type() === E.BUTTON_RELEASE && this.zoomPress != null) {
                if (event.get_button() === 1 && this.zoomPress === this.hoverZoom && this.hoverZoom >= 0)
                    this.updateZoom(this.hoverZoom === 0 ? -1 : 1);
                this.zoomPress = null;
                return;
            }
            if (this.inBar || (active && event.type() === E.MOTION))
                return;
        }
        switch (event.type()) {
        case E.MOTION: {
            const [x, y] = event.get_coords();
            this.point(x, y, event.get_state() & Clutter.ModifierType.SHIFT_MASK);
            break;
        }
        case E.KEY_PRESS: {
            this.stopApproach();
            const key = event.get_key_symbol();
            if (key === Clutter.KEY_Escape)
                this.cancel();
            if ([Clutter.KEY_Return, Clutter.KEY_KP_Enter, Clutter.KEY_space].includes(key))
                this.confirm(resolve);
            if (arrows.has(key)) {
                const [dx, dy] = arrows.get(key);
                this.x += dx;
                this.y += dy;
                this.refresh();
            }
            break;
        }
        case E.SCROLL: {
            const direction = event.get_scroll_direction();
            const D = Clutter.ScrollDirection;
            this.scroll += direction === D.SMOOTH ? event.get_scroll_delta()[1] :
                Number(direction === D.DOWN) - Number(direction === D.UP);
            if (Math.abs(this.scroll) >= 1) {
                this.updateZoom(Math.sign(this.scroll));
                this.scroll = 0;
            }
            break;
        }
        case E.BUTTON_RELEASE: {
            if (event.get_button() !== 1 && event.get_button() !== 3)
                break;
            const [x, y] = event.get_coords();
            if (x !== this.last[0] || y !== this.last[1])
                this.point(x, y, event.get_state() & Clutter.ModifierType.SHIFT_MASK);
            this.confirm(resolve, event.get_button() === 3);
            break;
        }
        }
    }
}
