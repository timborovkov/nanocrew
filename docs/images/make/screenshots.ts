// Browsers show these two when they ask someone whether to install the app. `pictures.ts` makes them from
// the newest pictures, and `bun docs/images/make/screenshots.ts` alone from those that are there.
import { resolve } from 'node:path';

const ROOT = resolve(import.meta.dir, '../../..');
const MANIFEST = `${ROOT}/public/manifest.webmanifest`;

/** Which picture becomes which file, and how wide. */
const SCREENS = [
    { picture: 'phone-chat-light', file: 'screen-phone.jpg', width: 585 },
    { picture: 'chat-light', file: 'screen-wide.jpg', width: 980 },
];

/** Chrome ignores a picture that's longer than this. */
const LONGEST = 2.3;

export async function makeScreenshots() {
    using view = new Bun.WebView({
        backend: {
            type: 'chrome',
            url: false,
            path: process.env.BUN_CHROME_PATH,
            argv: process.getuid?.() === 0 ? ['--no-sandbox'] : [],
        },
    });
    await view.navigate('about:blank');

    // One after the other, because there's one page to draw on...
    await SCREENS.reduce((before, screen) => before.then(() => make(view, screen)), done());
}

async function done() {}

async function make(view: Bun.WebView, { picture, file, width }: (typeof SCREENS)[number]) {
    const image = await Bun.file(`${ROOT}/docs/images/${picture}.webp`).bytes();
    // Chrome takes no WebP here, and JPEG has no see-through corners...
    const { data, height } = await view.evaluate<{ data: string; height: number }>(`(async () => {
        const image = new Image();
        image.src = 'data:image/webp;base64,${image.toBase64()}';
        await image.decode();
        const whole = Math.round((image.naturalHeight / image.naturalWidth) * ${width});
        const canvas = document.createElement('canvas');
        canvas.width = ${width};
        canvas.height = Math.min(whole, Math.floor(${width * LONGEST}));
        const brush = canvas.getContext('2d');
        brush.fillStyle = '#fff';
        brush.fillRect(0, 0, canvas.width, canvas.height);
        brush.imageSmoothingQuality = 'high';
        brush.drawImage(image, 0, 0, canvas.width, whole);

        return { data: canvas.toDataURL('image/jpeg', 0.8).split(',')[1], height: canvas.height };
    })()`);

    await Bun.write(`${ROOT}/public/icons/${file}`, Buffer.from(data, 'base64'));

    const manifest = await Bun.file(MANIFEST).text();
    const sizes = new RegExp(`("/icons/${file}",\\s*"sizes": ")[^"]*`);

    if (!sizes.test(manifest)) {
        throw new Error(`The manifest doesn’t name ${file}.`);
    }

    await Bun.write(MANIFEST, manifest.replace(sizes, `$1${width}x${height}`));
}

if (import.meta.main) {
    await makeScreenshots();
}
