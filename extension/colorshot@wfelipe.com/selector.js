import Clutter from 'gi://Clutter';
import Meta from 'gi://Meta';
import St from 'gi://St';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

export const clamp = (v, min, max) => Math.max(min, Math.min(v, max));

export function cursor(actor, name) {
    if (actor.set_cursor_type && Clutter.CursorType)
        actor.set_cursor_type(Clutter.CursorType[name]);
    else if (global.stage.set_cursor_type && Clutter.CursorType)
        global.stage.set_cursor_type(Clutter.CursorType[name]);
    else
        global.display.set_cursor(Meta.Cursor[name] ?? Meta.Cursor.CROSSHAIR);
}

function place(actor, x, y, w, h) {
    actor.set_position(x, y);
    actor.set_size(w, h);
}

export const panelStyle = 'background-color: rgba(18,24,35,0.95); color: white; ' +
    'border: 1px solid rgba(255,255,255,0.26); border-radius: 7px; ' +
    'font-family: monospace; box-shadow: 0 2px 6px rgba(0,0,0,0.32);';

export function beside(actor, x, y, w, h) {
    const m = Main.layoutManager.monitors.find(r => x >= r.x && y >= r.y &&
        x < r.x + r.width && y < r.y + r.height) ?? Main.layoutManager.primaryMonitor;
    const fit = (v, start, size, length) =>
        clamp(v + length + 20 <= start + size ? v + 16 : v - length - 16,
            start + 4, start + size - length - 4);
    actor.set_position(fit(x, m.x, m.width, w), fit(y, m.y, m.height, h));
}

function crosshair() {
    const icon = new St.DrawingArea({width: 33, height: 33});
    icon.connect('repaint', area => {
        const cr = area.get_context();
        cr.translate(16.5, 16.5);
        for (let i = 0; i < 4; i++) {
            cr.moveTo(4, 0);
            cr.lineTo(14, 0);
            cr.rotate(Math.PI / 2);
        }
        cr.setSourceRGBA(0.02, 0.06, 0.12, 0.95);
        cr.setLineWidth(3);
        cr.strokePreserve();
        cr.setSourceRGB(1, 1, 1);
        cr.setLineWidth(1);
        cr.stroke();
        cr.setSourceRGB(0.25, 0.78, 1);
        cr.arc(0, 0, 3, 0, Math.PI * 2);
        cr.stroke();
        cr.$dispose();
    });
    return icon;
}

export class Overlay {
    open(prepare = null) {
        this.width = global.stage.width;
        this.height = global.stage.height;
        this.actor = new St.Widget({reactive: true, width: this.width, height: this.height});
        Main.uiGroup.add_child(this.actor);
        this.grab = Main.pushModal(this.actor);
        if (this.grab.get_seat_state &&
            this.grab.get_seat_state() !== Clutter.GrabState.ALL)
            throw new Error('Cannot grab input');
        cursor(this.actor, prepare ? 'PROGRESS' : 'NONE');

        this.setup();
        this.pointer = crosshair();
        this.actor.add_child(this.pointer);
        if (prepare)
            this.pointer.hide();
        else
            this.point(...global.get_pointer().slice(0, 2));

        return new Promise((resolve, reject) => {
            this.cancel = () => resolve(null);
            this.monitors = Main.layoutManager.connect('monitors-changed', this.cancel);
            this.session = Main.sessionMode.connect('updated', this.cancel);
            if (prepare) {
                prepare().then(() => {
                    if (!this.actor)
                        return;
                    cursor(this.actor, 'NONE');
                    this.pointer.show();
                    this.point(...global.get_pointer().slice(0, 2));
                }).catch(reject);
            }
            this.actor.connect('captured-event', (_actor, event) => {
                // Mutter no admite que se detengan los cruces del puntero y avisa en el registro.
                const type = event.type();
                if (type === Clutter.EventType.ENTER || type === Clutter.EventType.LEAVE)
                    return Clutter.EVENT_PROPAGATE;
                try {
                    this.handle(event, resolve);
                } catch (error) {
                    reject(error);
                }
                return Clutter.EVENT_STOP;
            });
        });
    }

    close() {
        if (this.monitors)
            Main.layoutManager.disconnect(this.monitors);
        if (this.session)
            Main.sessionMode.disconnect(this.session);
        if (this.actor) {
            cursor(this.actor, 'DEFAULT');
            if (this.grab)
                Main.popModal(this.grab);
            this.actor.destroy();
            this.actor = null;
        }
    }

    point(x, y) {
        this.pointer.set_position(x - 16, y - 16);
    }
}

export class AreaSelector extends Overlay {
    setup() {
        const layer = new St.Widget({visible: false, width: this.width, height: this.height});
        this.actor.add_child(layer);
        this.layer = layer;
        const add = child => {
            layer.add_child(child);
            return child;
        };
        this.shade = Array.from({length: 4}, () =>
            add(new St.Widget({style: 'background-color: rgba(4,10,20,0.42);'})));
        this.outer = add(new St.Widget({style: 'border: 1px solid rgba(0,12,26,0.88);'}));
        this.inner = add(new St.Widget({style: 'border: 1px solid #4cc9ff;'}));
        this.label = new St.Label({
            x_align: Clutter.ActorAlign.CENTER,
            y_align: Clutter.ActorAlign.CENTER,
        });
        this.badge = add(new St.Bin({
            child: this.label,
            style: panelStyle + 'font-size: 12px; font-weight: bold;',
        }));

        const bar = () => add(new St.Widget({style: 'background-color: white;'}));
        this.corners = Array.from({length: 4}, () => [bar(), bar()]);
        this.coords = new St.Label({style: panelStyle + 'font-size: 10px; padding: 2px 6px;'});
        this.actor.add_child(this.coords);
    }

    point(x, y) {
        super.point(x, y);
        this.coords.text = `X ${x}  Y ${y}`;
        beside(this.coords, x, y, 110, 23);
    }

    handle(event, resolve) {
        const type = event.type();
        const E = Clutter.EventType;
        if (type === E.KEY_PRESS || type === E.KEY_RELEASE) {
            const key = event.get_key_symbol();
            if (key === Clutter.KEY_Escape)
                this.cancel();
            if (key === Clutter.KEY_space)
                this.space = type === E.KEY_PRESS;
            if ((key === Clutter.KEY_Shift_L || key === Clutter.KEY_Shift_R) && this.rect)
                this.move(this.lastX, this.lastY, type === E.KEY_PRESS);
            return;
        }
        if (type !== E.MOTION && type !== E.BUTTON_PRESS && type !== E.BUTTON_RELEASE)
            return;
        if (type !== E.MOTION && event.get_button() !== 1)
            return;
        const [px, py] = event.get_coords();
        const x = clamp(Math.round(px), 0, this.width);
        const y = clamp(Math.round(py), 0, this.height);
        this.point(x, y);
        if (type === E.BUTTON_PRESS) {
            this.ax = x;
            this.ay = y;
            this.monitor = Main.layoutManager.monitors.find(m =>
                px >= m.x && px < m.x + m.width && py >= m.y && py < m.y + m.height);
        }
        if (!this.monitor)
            return;
        this.move(x, y, event.get_state() & Clutter.ModifierType.SHIFT_MASK);
        if (type === E.BUTTON_RELEASE) {
            const r = this.rect;
            resolve(r.width < 3 || r.height < 3 ? this.monitor : r);
        }
    }

    move(x, y, square) {
        const W = this.width, H = this.height;
        if (this.space && this.rect) {
            const r = this.rect;
            const dx = clamp(x - this.lastX, -r.x, W - r.x - r.width);
            const dy = clamp(y - this.lastY, -r.y, H - r.y - r.height);
            this.ax += dx;
            this.ay += dy;
            r.x += dx;
            r.y += dy;
        } else {
            const a = this.ax, b = this.ay;
            let w = Math.abs(x - a), h = Math.abs(y - b);
            if (square)
                w = h = Math.min(Math.max(w, h), x < a ? a : W - a, y < b ? b : H - b);
            this.rect = {x: x < a ? a - w : a, y: y < b ? b - h : b, width: w, height: h};
        }
        this.lastX = x;
        this.lastY = y;
        this.draw(this.rect);
    }

    draw({x, y, width: w, height: h}) {
        const W = this.width, H = this.height;
        const [top, bottom, left, right] = this.shade;
        place(top, 0, 0, W, y);
        place(bottom, 0, y + h, W, H - y - h);
        place(left, 0, y, x, h);
        place(right, x + w, y, W - x - w, h);
        place(this.outer, x - 2, y - 2, w + 4, h + 4);
        place(this.inner, x - 1, y - 1, w + 2, h + 2);
        const length = Math.min(12, Math.floor(Math.min(w, h) / 3));
        this.corners.forEach(([horizontal, vertical], i) => {
            horizontal.visible = vertical.visible = length >= 4;
            const cx = i % 2 ? x + w : x - 2;
            const cy = i >= 2 ? y + h : y - 2;
            place(horizontal, cx - (i % 2 ? length - 2 : 0), cy, length, 2);
            place(vertical, cx, cy - (i >= 2 ? length - 2 : 0), 2, length);
        });
        const scale = this.monitor.geometry_scale ?? 1;
        this.label.text = `${Math.round(w * scale)} × ${Math.round(h * scale)}`;
        place(this.badge, clamp(Math.round(x + w / 2) - 55, 0, W - 110),
            clamp(y >= 34 ? y - 34 : y + h + 8, 0, H - 26), 110, 26);
        this.layer.show();
    }
}
