import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const SCHEMA = 'org.gnome.settings-daemon.plugins.media-keys';
const BASE = '/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/';
const M = Clutter.ModifierType;
const MODS = {
    Control: M.CONTROL_MASK, Primary: M.CONTROL_MASK,
    Shift: M.SHIFT_MASK, Alt: M.MOD1_MASK, Super: M.SUPER_MASK,
};

function matches(event, binding) {
    const parts = binding.split('>');
    const key = parts.pop();
    let mask = 0;
    for (const part of parts) {
        const flag = MODS[part.slice(1)];
        if (!flag)
            return false;
        mask |= flag;
    }
    const state = event.get_state() & (M.CONTROL_MASK | M.SHIFT_MASK |
        M.MOD1_MASK | M.SUPER_MASK | M.MOD4_MASK);
    if (state !== mask)
        return false;
    // Como base_key en preferences.rs: Mayús+2 produce @ o " según la distribución.
    if ((mask & M.SHIFT_MASK) && /^[0-9]$/.test(key))
        return event.get_key_code() === 10 + '1234567890'.indexOf(key);
    const sym = event.get_key_symbol();
    return sym === Clutter[`KEY_${key}`] ||
        (/^[a-z]$/i.test(key) && String.fromCharCode(sym).toLowerCase() === key.toLowerCase());
}

// Los atajos personalizados de GNOME no se despachan en modo POPUP.
// Solo el actor del menú recibe estos eventos, incluso antes que el escenario.
export class PopupShortcuts {
    constructor() {
        this.settings = new Gio.Settings({schema_id: SCHEMA});
        this.items = ['area', 'full', 'ocr', 'repeat', 'delayed', 'color', 'window'].map(action => {
            const path = `${BASE}colorshot-${action}/`;
            const item = new Gio.Settings({schema_id: `${SCHEMA}.custom-keybinding`, path});
            return {action, path, item};
        });
        this.focusId = global.stage.connect('notify::key-focus', () => this.update());
        this.update();
    }

    update() {
        const actor = Main.actionMode === Shell.ActionMode.POPUP
            ? global.stage.get_grab_actor?.() ?? global.stage.get_key_focus() : null;
        if (actor === this.actor)
            return;
        this.detach();
        if (!actor)
            return;
        this.actor = actor;
        actor.connectObject('captured-event', (_actor, event) => this.handle(event),
            'destroy', () => { this.actor = null; }, this);
    }

    detach() {
        this.actor?.disconnectObject(this);
        this.actor = null;
    }

    destroy() {
        global.stage.disconnect(this.focusId);
        this.detach();
    }

    handle(event) {
        if (event.type() !== Clutter.EventType.KEY_PRESS ||
            Main.actionMode !== Shell.ActionMode.POPUP ||
            Main.sessionMode.isLocked || Main.sessionMode.isGreeter)
            return Clutter.EVENT_PROPAGATE;

        const installed = this.settings.get_strv('custom-keybindings');
        for (const {action, path, item} of this.items) {
            if (!installed.includes(path))
                continue;
            if (!matches(event, item.get_string('binding')))
                continue;
            try {
                const [, argv] = GLib.shell_parse_argv(item.get_string('command'));
                if (argv.length !== 2 || argv[1] !== action ||
                    GLib.path_get_basename(argv[0]) !== 'colorshot')
                    continue;
                if (!(event.get_flags() & Clutter.EventFlags.FLAG_REPEATED))
                    Gio.Subprocess.new(argv, Gio.SubprocessFlags.NONE);
                return Clutter.EVENT_STOP;
            } catch (error) {
                console.error(error);
            }
        }
        return Clutter.EVENT_PROPAGATE;
    }
}
