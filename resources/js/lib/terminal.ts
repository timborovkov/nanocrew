import type { FitAddon } from '@xterm/addon-fit';
import type { ILink, ITheme, Terminal as Xterm } from '@xterm/xterm';

import { copyText } from '@/lib/clipboard';
import { connectionHints, connectLine } from '@/lib/terminal-line';
import type { Which } from '@/lib/terminal-line';
import { addressesIn, webAddress } from '@/lib/terminal-links';

/** How many letters fit. */
export interface Size {
    columns: number;
    rows: number;
}

export interface TerminalOptions {
    /** Where the server lets a page connect to it. */
    path: string;
    /** The first thing it says is there, so its computer is on. */
    onOpen: (terminal: OpenTerminal) => void;
    /** The connection is lost or there again. What runs in it goes on, and nothing can be typed meanwhile. */
    onAway: (isAway: boolean) => void;
    /** What it said stays on the page. */
    onEnd: (reason: string) => void;
    /** Someone picked a web address in it. */
    onAddress: (address: string) => void;
    /** Someone with only a keyboard wants to get out of it. */
    onLeave: () => void;
    /** The next key isn't pressed together with Ctrl any more. */
    onControlUsed: () => void;
}

/** What a page can do with a terminal that's open. */
export interface OpenTerminal {
    focus: () => void;
    paste: (text: string) => void;
    press: (key: Key) => void;
    /** Press the next key together with Ctrl, for whoever has no such key. */
    holdControl: (held: boolean) => void;
    /** What someone selected, or else what's in sight. */
    text: () => string;
    /** Have a screen reader hear what it says. */
    announce: (on: boolean) => void;
}

const SCROLLBACK = 5000;
/** Far below what the server takes at once, so a large paste holds up nothing else. */
const PIECE_BYTES = 64 * 1024;

export function terminalAddress(
    path: string,
    { columns, rows }: Size,
    { id, had }: Which,
    page: string,
): string {
    const address = new URL(path, page);
    address.protocol = address.protocol.replace('http', 'ws');
    address.searchParams.set('columns', String(columns));
    address.searchParams.set('rows', String(rows));
    address.searchParams.set('id', id);

    if (had) {
        address.searchParams.set('got', String(had.got));
        address.searchParams.set('drawn', String(had.drawn));
    }

    return address.href;
}

/** What `src/http/handlers/terminals.rs` closes a connection with. */
export function endingOf(
    { code, reason }: Pick<CloseEvent, 'code' | 'reason'>,
    wasOpen = true,
): string {
    switch (code) {
        case 1000:
            return 'The terminal ended, or the computer turned off.';
        case 4000:
            return reason || 'The terminal couldn’t be opened.';
        case 4001:
            return 'The terminal was closed, because nobody typed for 30 minutes.';
        case 4005:
            return 'The terminal ended while the connection was lost.';
        default:
            return wasOpen
                ? 'The connection was lost, and what was started here has ended.'
                : 'The terminal couldn’t connect. Try again in a moment.';
    }
}

/** What someone typed or pasted, in pieces that the server takes. */
export function piecesOf(typed: Uint8Array, size = PIECE_BYTES): Uint8Array<ArrayBuffer>[] {
    return Array.from({ length: Math.ceil(typed.length / size) }, (_, index) =>
        typed.slice(index * size, (index + 1) * size),
    );
}

/** What was pasted, without what a terminal would take for a key someone pressed. */
export function withoutKeys(pasted: string): string {
    return pasted.replaceAll(/(?![\t\n\r])\p{Cc}/gu, '');
}

const FINAL = { ArrowUp: 'A', ArrowDown: 'B', ArrowRight: 'C', ArrowLeft: 'D' };

export type Key = 'Escape' | 'Tab' | keyof typeof FINAL;

/** What a terminal sends for a key. A program can ask for other arrows. */
export function bytesOf(key: Key, { control = false, program = false } = {}): string {
    if (key === 'Escape') {
        return '\u001b';
    }

    if (key === 'Tab') {
        return '\t';
    }

    if (control) {
        return `\u001b[1;5${FINAL[key]}`;
    }

    return `\u001b${program ? 'O' : '['}${FINAL[key]}`;
}

/** What Ctrl makes of a letter, or nothing if it makes nothing of it. */
export function withControl(typed: string): string | null {
    if (/^[ a-z@[\\\]^_]$/i.test(typed)) {
        return String.fromCharCode(typed.toUpperCase().charCodeAt(0) & 31);
    }

    return null;
}

/** The colours of a terminal, from those of the page. `read` gives one of `tokens.css`. */
export function themeOf(read: (name: string) => string, dark: boolean): ITheme {
    const red = read('destructive');
    const cyan = read('code-type');
    const [black, white] = dark ? ['input', 'muted-foreground'] : ['foreground', 'input'];

    return {
        background: read('background'),
        foreground: read('foreground'),
        cursor: read('foreground'),
        cursorAccent: read('background'),
        // As much as `::selection` on the rest of the page...
        selectionBackground: `${read('primary')}40`,
        black: read(black),
        red,
        green: read('code-string'),
        yellow: read('code-number'),
        blue: read('code-name'),
        magenta: read('code-keyword'),
        cyan,
        white: read(white),
        brightBlack: read('muted-foreground'),
        brightRed: red,
        brightGreen: read('status-working'),
        brightYellow: read('warning'),
        brightBlue: read('link'),
        brightMagenta: read('code-attribute'),
        brightCyan: cyan,
        brightWhite: read(dark ? 'foreground' : 'background'),
    };
}

/** A colour as a browser computes it in sRGB, such as `color(srgb 0.2 0.3 1)`, for what only knows `#rrggbb`. */
export function hexOf(computed: string): string {
    const parts = computed.match(/-?\d*\.?\d+(?:e-?\d+)?/g)?.slice(0, 3) ?? [];
    const scale = computed.startsWith('color(') ? 255 : 1;
    const bytes = parts.map((part) =>
        Math.round(Math.min(Math.max(Number(part) * scale, 0), 255))
            .toString(16)
            .padStart(2, '0'),
    );

    return `#${bytes.join('').padStart(6, '0')}`;
}

/** The colours the page has right now. */
function readTheme(target: HTMLElement): ITheme {
    const probe = document.createElement('span');
    target.append(probe);

    const theme = themeOf((name) => {
        // Mixed with itself it stays the same, and comes out in sRGB...
        probe.style.color = `color-mix(in srgb, var(--${name}), var(--${name}))`;

        return hexOf(getComputedStyle(probe).color);
    }, document.documentElement.dataset.theme === 'dark');

    probe.remove();

    return theme;
}

type Loaded = [
    { Terminal: typeof Xterm },
    { FitAddon: typeof FitAddon },
    // Its styles.
    unknown,
];

/** Show a new terminal in an element, until the returned function is called, which ends what runs in it. */
export function openTerminal(target: HTMLElement, options: TerminalOptions): () => void {
    let left = false;
    let close = () => {};

    const connect = ([{ Terminal }, { FitAddon: Fit }]: Loaded) => {
        if (!left) {
            close = start(new Terminal(settings(target, options)), new Fit(), target, options);
        }
    };

    Promise.all([
        import('@xterm/xterm'),
        import('@xterm/addon-fit'),
        import('@xterm/xterm/css/xterm.css'),
    ])
        .then(connect)
        .catch(() => {
            if (!left) {
                options.onEnd('The terminal couldn’t be loaded.');
            }
        });

    return () => {
        left = true;
        close();
    };
}

function settings(target: HTMLElement, { onAddress }: TerminalOptions) {
    return {
        theme: readTheme(target),
        fontFamily: getComputedStyle(target).fontFamily,
        fontSize: parseFloat(getComputedStyle(target).fontSize),
        minimumContrastRatio: 4.5,
        scrollback: SCROLLBACK,
        // With Option, someone on a Mac can select text where a program takes the mouse...
        macOptionClickForcesSelection: true,
        // A program can give a link other words than its address, so people see that before it opens...
        linkHandler: { activate: (_: MouseEvent, text: string) => pick(text, onAddress) },
    };
}

function pick(text: string, onAddress: (address: string) => void): void {
    const address = webAddress(text);

    if (address) {
        onAddress(address);
    }
}

function start(
    terminal: Xterm,
    fit: FitAddon,
    target: HTMLElement,
    options: TerminalOptions,
): () => void {
    let holdsControl = false;

    terminal.loadAddon(fit);
    terminal.open(target);
    fit.fit();

    const line = connectLine({
        address: (which) => {
            const size = { columns: terminal.cols, rows: terminal.rows };

            return terminalAddress(options.path, size, which, window.location.href);
        },
        // It may have changed since the address was made...
        onConnect: () => resize(),
        onOpen: () => options.onOpen(opened),
        onSaid: (said, drew) => terminal.write(said, drew),
        onAway: (isAway) => {
            terminal.options.disableStdin = isAway;
            options.onAway(isAway);
        },
        onEnd: (event, wasOpen) => {
            terminal.options.disableStdin = true;
            // Nothing is typed here any more, so the cursor goes...
            terminal.write('\u001b[?25l');
            options.onEnd(endingOf(event, wasOpen));
        },
        hints: connectionHints,
    });

    const type = (typed: Uint8Array) => piecesOf(typed).forEach((piece) => line.type(piece));
    const resize = () => line.tell({ resize: [terminal.cols, terminal.rows] });
    const letGoOfControl = () => {
        holdsControl = false;
        options.onControlUsed();
    };

    terminal.onResize(resize);
    terminal.onData((typed) => {
        const changed = holdsControl ? withControl(typed) : null;

        if (changed !== null) {
            letGoOfControl();
        }

        type(new TextEncoder().encode(changed ?? typed));
    });
    // Where the mouse is, for old programs, which isn't text...
    terminal.onBinary((typed) => type(Uint8Array.from(typed, (byte) => byte.charCodeAt(0))));
    terminal.registerLinkProvider({
        provideLinks: (line, give) => give(linksIn(terminal, line, options.onAddress)),
    });
    terminal.attachCustomKeyEventHandler((event) => isForTerminal(event, terminal, options));

    const opened: OpenTerminal = {
        focus: () => terminal.focus(),
        paste: (text) => {
            terminal.paste(withoutKeys(text));
            terminal.focus();
        },
        press: (key) => {
            const program = terminal.modes.applicationCursorKeysMode;
            terminal.input(bytesOf(key, { control: holdsControl, program }));

            if (holdsControl) {
                letGoOfControl();
            }
        },
        holdControl: (held) => {
            holdsControl = held;
        },
        text: () => selected(terminal) || inSight(terminal),
        announce: (on) => {
            terminal.options.screenReaderMode = on;
        },
    };

    const stopFollowing = [
        followSize(target, fit),
        followTheme(target, terminal),
        followClipboard(target, terminal),
        followFinger(target, terminal),
    ];

    return () => {
        line.close();
        stopFollowing.forEach((stop) => stop());
        terminal.dispose();
    };
}

/** Whether a key goes to the terminal, or does something on the page. */
function isForTerminal(event: KeyboardEvent, terminal: Xterm, { onLeave }: TerminalOptions) {
    if (event.key === 'F6') {
        event.preventDefault();

        if (event.type === 'keydown') {
            onLeave();
        }

        return false;
    }

    // On a Mac, Cmd copies and pastes, and Ctrl is only for the terminal...
    if (isMac() || !event.ctrlKey || event.altKey || event.metaKey) {
        return true;
    }

    if (isLetter(event, 'c') && terminal.hasSelection()) {
        // Without Shift the browser copies by itself. With it, some open their tools for developers...
        if (event.shiftKey && event.type === 'keydown') {
            event.preventDefault();
            void copyText(selected(terminal)).then(() => terminal.clearSelection());
        }

        return false;
    }

    // The browser pastes, which says what's on the clipboard...
    return !isLetter(event, 'v');
}

/** Whether it's this letter's key. Keyboards for other alphabets have it where English ones do. */
function isLetter({ key, code }: KeyboardEvent, letter: string): boolean {
    return /^[a-z]$/i.test(key)
        ? key.toLowerCase() === letter
        : code === `Key${letter.toUpperCase()}`;
}

function isMac(): boolean {
    return /Mac|iPhone|iPad/.test(navigator.platform);
}

/** What someone selected. An address that a program broke into lines is in one piece again. */
function selected(terminal: Xterm): string {
    const text = terminal.getSelection();
    const { start: from, end: to } = terminal.getSelectionPosition() ?? {};

    if (!from || !to || !text.includes('\n')) {
        return text;
    }

    const joined = text.replaceAll(/\s/g, '');
    const addresses = addressesIn(to.y, (row) => rowOf(terminal, row));

    return addresses.some((address) => address.text === joined) ? joined : text;
}

function inSight(terminal: Xterm): string {
    const { buffer, rows } = terminal;
    const lines = Array.from({ length: rows }, (_, index) => {
        const line = buffer.active.getLine(buffer.active.viewportY + index);
        const start = index === 0 || line?.isWrapped ? '' : '\n';

        return start + (line?.translateToString(true) ?? '');
    });

    return lines.join('').trimEnd();
}

function rowOf(terminal: Xterm, row: number) {
    const line = terminal.buffer.active.getLine(row);

    if (!line) {
        return undefined;
    }

    const cells = Array.from({ length: terminal.cols }, (_, column) => {
        const cell = line.getCell(column);

        return cell?.getWidth() === 0 ? '' : cell?.getChars() || ' ';
    });

    return { cells, goesOn: line.isWrapped };
}

/** The addresses in a line, which is counted from 1 as its columns are. */
function linksIn(terminal: Xterm, line: number, onAddress: (address: string) => void): ILink[] {
    return addressesIn(line - 1, (row) => rowOf(terminal, row)).map(({ text, from, to }) => ({
        text,
        range: {
            start: { x: from.column + 1, y: from.row + 1 },
            end: { x: to.column + 1, y: to.row + 1 },
        },
        activate: () => pick(text, onAddress),
    }));
}

function followSize(target: HTMLElement, fit: FitAddon): () => void {
    const sizes = new ResizeObserver(() => fit.fit());
    sizes.observe(target);

    return () => sizes.disconnect();
}

function followTheme(target: HTMLElement, terminal: Xterm): () => void {
    const themes = new MutationObserver(() => {
        terminal.options.theme = readTheme(target);
    });
    themes.observe(document.documentElement, { attributeFilter: ['data-theme'] });

    return () => themes.disconnect();
}

/** Copy and paste as the browser does it, which also works on a plain http address. */
function followClipboard(target: HTMLElement, terminal: Xterm): () => void {
    const copy = (event: ClipboardEvent) => {
        if (terminal.hasSelection()) {
            event.preventDefault();
            event.stopPropagation();
            event.clipboardData?.setData('text/plain', selected(terminal));

            // So that the next Ctrl+C interrupts...
            if (!isMac()) {
                terminal.clearSelection();
            }
        }
    };
    const paste = (event: ClipboardEvent) => {
        event.preventDefault();
        event.stopPropagation();
        terminal.paste(withoutKeys(event.clipboardData?.getData('text/plain') ?? ''));
    };

    target.addEventListener('copy', copy, { capture: true });
    target.addEventListener('paste', paste, { capture: true });

    return () => {
        target.removeEventListener('copy', copy, { capture: true });
        target.removeEventListener('paste', paste, { capture: true });
    };
}

/** Scroll with a finger, which xterm.js doesn't do. */
function followFinger(target: HTMLElement, terminal: Xterm): () => void {
    let last: number | null = null;

    const touch = ({ touches }: TouchEvent) => {
        last = touches.length === 1 ? (touches[0]?.clientY ?? null) : null;
    };
    const move = (event: TouchEvent) => {
        const now = event.touches[0]?.clientY;

        if (last === null || now === undefined) {
            return;
        }

        event.preventDefault();

        const height = target.clientHeight / terminal.rows;
        const lines = Math.trunc((last - now) / height);

        if (lines !== 0) {
            last -= lines * height;
            scroll(terminal, lines, event.touches[0]);
        }
    };

    target.addEventListener('touchstart', touch, { passive: true });
    target.addEventListener('touchmove', move, { passive: false });

    return () => {
        target.removeEventListener('touchstart', touch);
        target.removeEventListener('touchmove', move);
    };
}

function scroll(terminal: Xterm, lines: number, at?: Touch): void {
    if (terminal.buffer.active.type === 'normal' && terminal.modes.mouseTrackingMode === 'none') {
        terminal.scrollLines(lines);

        return;
    }

    // A program that fills the screen scrolls by itself, and knows a wheel...
    terminal.element?.dispatchEvent(
        new WheelEvent('wheel', {
            deltaMode: WheelEvent.DOM_DELTA_LINE,
            deltaY: lines,
            clientX: at?.clientX,
            clientY: at?.clientY,
            bubbles: true,
            cancelable: true,
        }),
    );
}
