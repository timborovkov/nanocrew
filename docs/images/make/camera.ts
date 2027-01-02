import type Person from './person';

type Theme = 'light' | 'dark';

interface View {
    width: number;
    height: number;
    phone?: boolean;
}

interface Cut {
    x: number;
    y: number;
    width: number;
    height: number;
}

const FOLDER = `${import.meta.dir}/..`;

/** Takes pictures of the app in Chrome, in both themes. */
export default class Camera {
    private readonly view = new Bun.WebView({
        backend: {
            type: 'chrome',
            url: false,
            path: process.env.BUN_CHROME_PATH,
            // Chrome refuses its own sandbox to root,
            // and has no mouse here, which would show the buttons that appear under one...
            argv: [
                '--hide-scrollbars',
                // HTML runs in a process of its own otherwise, which doesn't hear of the size and the theme...
                '--disable-features=IsolateSandboxedIframes',
                '--blink-settings=primaryHoverType=2,availableHoverTypes=2,primaryPointerType=4,availablePointerTypes=4',
                ...(process.getuid?.() === 0 ? ['--no-sandbox'] : []),
            ],
        },
    });

    constructor(private readonly address: string) {}

    async start(person: Person, zone: string) {
        await this.view.navigate('about:blank');
        await this.view.cdp('Emulation.setTimezoneOverride', { timezoneId: zone });
        // As if they had been asked to install the app already, or that line is above every page...
        await this.view.cdp('Page.addScriptToEvaluateOnNewDocument', {
            source: "try { localStorage.setItem('install-offer', 'settled') } catch {}",
        });
        await this.view.cdp('Network.setCookies', {
            cookies: person.cookieList.map((cookie) => ({ ...cookie, url: this.address })),
        });
    }

    /** Open a page as it looks on a window or phone of this size. */
    async open(path: string, view: View) {
        await this.resize(view);
        await this.view.cdp('Emulation.setEmulatedMedia', {
            features: [{ name: 'prefers-reduced-motion', value: 'reduce' }],
        });
        await this.view.navigate(new URL(path, this.address).href);
        await this.see('document.querySelector("main, [data-from], h1")');
    }

    /** Open a chat in a window just high enough for all that was said from this message on. */
    async openChat(path: string, first: string, view: Omit<View, 'height'>): Promise<number> {
        await this.open(path, { ...view, height: 2000 });
        await this.see(
            `document.querySelector('.chat-log')?.innerText.includes(${JSON.stringify(first)})`,
        );
        await Bun.sleep(1000);

        const height = await this.view.evaluate<number>(`(() => {
            const log = document.querySelector('.chat-log');
            const scroller = log.parentElement.parentElement.getBoundingClientRect();
            const parts = [...log.children];
            const first = parts.findLast((part) => part.innerText.includes(${JSON.stringify(first)}));
            const start = first === parts[1] ? parts[0] : first;
            const said = parts.at(-1).getBoundingClientRect().bottom - start.getBoundingClientRect().top;

            return Math.ceil(innerHeight - scroller.height + said + 32);
        })()`);

        await this.resize({ ...view, height });
        await Bun.sleep(1000);

        return height;
    }

    private async resize({ width, height, phone = false }: View) {
        await this.view.cdp('Emulation.setDeviceMetricsOverride', {
            width,
            height,
            deviceScaleFactor: 2,
            mobile: phone,
        });
        await this.view.cdp('Emulation.setTouchEmulationEnabled', { enabled: phone });
    }

    click(selector: string) {
        return this.view.click(selector);
    }

    run(script: string) {
        return this.view.evaluate(script);
    }

    /** Wait until this is true on the page. */
    async see(what: string) {
        for (let tries = 0; tries < 150; tries++) {
            if (await this.view.evaluate(`Boolean(${what})`)) {
                return;
            }

            await Bun.sleep(200);
        }

        throw new Error(`Never saw ${what} at ${this.view.url}`);
    }

    /** Save what's open, in both themes. The cut is a script that says which part. The margin goes around it. */
    async take(name: string, { cut, margin = 0 }: { cut?: string; margin?: number } = {}) {
        // Nothing should look as if someone was about to do something with it...
        await this.run('document.activeElement?.blur()');

        for (const theme of ['light', 'dark'] satisfies Theme[]) {
            await this.view.cdp('Emulation.setEmulatedMedia', {
                features: [
                    { name: 'prefers-color-scheme', value: theme },
                    { name: 'prefers-reduced-motion', value: 'reduce' },
                ],
            });
            await this.run(`document.documentElement.dataset.theme = '${theme}'`);
            await Bun.sleep(600);

            const { data } = await this.view.cdp<{ data: string }>('Page.captureScreenshot', {
                format: 'png',
                clip: cut && (await this.cutOut(cut)),
            });

            await Bun.write(
                `${FOLDER}/${name}-${theme}.webp`,
                await framed(
                    data,
                    theme,
                    await this.view.evaluate<string>(
                        'getComputedStyle(document.querySelector(".app-screen")).backgroundColor',
                    ),
                    margin,
                ),
            );
        }
    }

    private async cutOut(cut: string) {
        const { x, y, width, height } = await this.view.evaluate<Cut>(cut);

        return {
            x: Math.round(x),
            y: Math.round(y),
            width: Math.round(width),
            height: Math.round(height),
            scale: 1,
        };
    }

    close() {
        this.view.close();
    }
}

/** Round the corners and draw a thin edge, because a page may have the same colour. */
async function framed(png: string, theme: Theme, ground: string, margin: number): Promise<Buffer> {
    using view = new Bun.WebView({
        backend: {
            type: 'chrome',
            path: process.env.BUN_CHROME_PATH,
            argv: process.getuid?.() === 0 ? ['--no-sandbox'] : [],
        },
    });
    const line = theme === 'light' ? 'rgb(0 0 0 / 0.14)' : 'rgb(255 255 255 / 0.2)';

    await view.navigate('about:blank');
    await view.cdp('Emulation.setDefaultBackgroundColorOverride', {
        color: { r: 0, g: 0, b: 0, a: 0 },
    });

    const size = await view.evaluate<{ width: number; height: number }>(`(async () => {
        document.body.style.margin = 0;
        document.body.innerHTML = '<div style="position:relative;width:fit-content;overflow:hidden;border-radius:12px;padding:${margin}px;background:${ground}"><img style="display:block;zoom:0.5"><div style="position:absolute;inset:0;border:1px solid ${line};border-radius:12px"></div></div>';
        const image = document.querySelector('img');
        image.src = 'data:image/png;base64,${png}';
        await image.decode();
        return { width: image.naturalWidth / 2 + ${2 * margin}, height: image.naturalHeight / 2 + ${2 * margin} };
    })()`);

    await view.cdp('Emulation.setDeviceMetricsOverride', {
        ...size,
        deviceScaleFactor: 2,
        mobile: false,
    });

    const { data } = await view.cdp<{ data: string }>('Page.captureScreenshot', {
        format: 'webp',
        quality: 82,
        clip: { x: 0, y: 0, ...size, scale: 1 },
    });

    return Buffer.from(data, 'base64');
}
