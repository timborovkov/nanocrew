// Makes the pictures in the README and the guides: `bun run pictures`. docs/development.md says what
// it needs. It starts a Nanocrew of its own in a new folder, and never touches one that's there.
import { existsSync } from 'node:fs';
import { mkdtemp, mkdir, rm, symlink } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

import { Database } from 'bun:sqlite';

import Camera from './camera';
import Person from './person';
import { makeScreenshots } from './screenshots';
import { startServices } from './services';
import { ASKED, NANOS, ROUTINE, SHOP, TASKS } from './story';
import type { Name } from './story';

const ROOT = resolve(import.meta.dir, '../../..');
const PORT = await freePort();
const ADDRESS = `http://127.0.0.1:${PORT}`;

// Somewhere it's past eight in the morning now, because that's when the story happens. These names
// count backwards: GMT+3 is three hours behind.
const HOURS = ((new Date().getUTCHours() + 4) % 24) - 12;
const ZONE = `Etc/GMT${HOURS < 0 ? '' : '+'}${HOURS}`;

interface Waiting {
    message_id: number;
    questions: { id: string; tool: string }[];
}

interface Crew {
    crew: { id: number; name: Name; status: string }[];
    groups: { status: string; working: boolean }[];
}

interface Board {
    people: { id: number; name: string }[];
    board: { columns: { tasks: { id: number; version: number; title: string }[] }[] };
}

/** What someone is asked, and everything they need to decide. */
const QUESTION = `(() => {
    const [asked] = [...document.querySelectorAll('.chat-tool[data-asks]')].slice(-1);
    const [card] = [...document.querySelectorAll('.chat-card')].slice(-1);
    const { x, y, width } = asked.getBoundingClientRect();
    const { bottom } = card.getBoundingClientRect();

    return { x, y, width, height: bottom - y };
})()`;

const folder = await mkdtemp(join(tmpdir(), 'nanocrew-pictures-'));
const services = startServices();
let server: Bun.Subprocess | undefined;
let camera: Camera | undefined;
let cleaning: Promise<void> | undefined;

process.once('SIGINT', () => {
    void cleanUp().finally(() => process.exit(130));
});

try {
    server = await startServer();
    camera = new Camera(ADDRESS);
    await tell(camera);
    await makeScreenshots();
} finally {
    await cleanUp();
}

/** Once, also when Ctrl+C makes the story fail as well. */
function cleanUp(): Promise<void> {
    cleaning ??= removeAll();

    return cleaning;
}

async function removeAll() {
    camera?.close();
    server?.kill();
    await server?.exited;
    await services.stop(true);
    await removeComputers();
    await rm(folder, { recursive: true, force: true });
}

/** A port nothing uses, so this never talks to a Nanocrew that was already there. */
async function freePort(): Promise<number> {
    const probe = Bun.serve({ port: 0, hostname: '127.0.0.1', fetch: () => new Response() });
    const { port } = probe;
    await probe.stop(true);

    return port ?? 0;
}

/** Start the app with nothing but these settings, where it finds neither an `.env` nor any data. */
async function startServer() {
    const program = join(process.env.CARGO_TARGET_DIR ?? join(ROOT, 'target'), 'debug/nanocrew');
    const options = {
        cwd: folder,
        env: {
            PATH: process.env.PATH,
            HOME: folder,
            DOCKER_HOST: process.env.DOCKER_HOST,
            APP_ENV: 'production',
            APP_DEBUG: 'false',
            APP_KEY: `base64:${Buffer.from(crypto.getRandomValues(new Uint8Array(32))).toString('base64')}`,
            APP_NAME: 'Nanocrew',
            TELEMETRY: 'off',
            APP_URL: ADDRESS,
            LOG_CHANNEL: 'stderr',
            LOG_LEVEL: 'warn',
            DB_CONNECTION: 'sqlite',
            DATABASE_URL: `sqlite://${folder}/storage/app/database.sqlite?mode=rwc&journal_mode=wal&busy_timeout=5000`,
            SESSION_DRIVER: 'database',
            CACHE_STORE: 'database',
            SHARE_SERVER_MODEL: 'true',
            ANTHROPIC_API_KEY: 'not-a-key',
            ANTHROPIC_BASE_URL: new URL('/v1', services.url).href,
            CONNECTIONS_ON_OWN_NETWORK: 'true',
            SANDBOX_IMAGE: process.env.PICTURES_IMAGE ?? 'nanocrew-desktop',
            SANDBOX_NETWORK: 'bridge',
            SANDBOX_MEMORY: '1g',
        },
        stdout: 'inherit',
        stderr: 'inherit',
    } as const;

    await mkdir(join(folder, 'storage/app'), { recursive: true });
    await symlink(join(ROOT, 'public'), join(folder, 'public'));
    await mkdir(join(folder, 'resources'));
    await symlink(join(ROOT, 'resources/views'), join(folder, 'resources/views'));

    if ((await Bun.spawn([program, 'migrate', '--force'], options).exited) !== 0) {
        throw new Error('The database can’t be made.');
    }

    const running = Bun.spawn([program, 'serve', '--port', String(PORT)], options);

    for (let tries = 0; tries < 100 && running.exitCode === null; tries++) {
        const up = await fetch(`${ADDRESS}/up`).catch(() => null);

        // If it has ended, whatever answers is something else...
        if (up?.ok && running.exitCode === null) {
            return running;
        }

        await Bun.sleep(200);
    }

    running.kill();
    throw new Error('Nanocrew doesn’t start.');
}

async function tell(camera: Camera) {
    const mara = await signUp();
    const nanos = await hire(mara);
    await connectMail(mara, [nanos.Pip, nanos.Ledger]);
    await camera.start(mara, ZONE);

    // Pip does its round every morning, and Mara answers on her phone.
    await mara.post(`/nanos/${nanos.Pip}/routines`, ROUTINE);
    const { routines } = await mara.props<{ routines: { id: number }[] }>(
        `/nanos/${nanos.Pip}`,
        'routines',
    );
    await mara.post(`/routines/${routines[0]?.id}/run`);
    await settle(mara);
    await say(mara, nanos.Pip, ASKED.monday);

    // Scout orders in the browser on its own computer, and stops before it costs money.
    await openShop(mara, nanos.Scout);
    await say(mara, nanos.Scout, ASKED.order);
    await allow(mara, nanos.Scout);
    await allow(mara, nanos.Scout);
    const phone = { width: 390, phone: true };
    // They're shown side by side, so both are as high as the longer chat needs.
    const height = Math.max(
        await camera.openChat(`/nanos/${nanos.Pip}`, 'Today', phone),
        await camera.openChat(`/nanos/${nanos.Scout}`, ASKED.order, phone),
    );
    await camera.open(`/nanos/${nanos.Scout}`, { ...phone, height });
    await camera.take('phone-approval');
    await camera.open(`/nanos/${nanos.Pip}`, { ...phone, height });
    await camera.take('phone-chat');
    await camera.open(`/nanos/${nanos.Scout}`, { width: 700, height: 900 });
    await camera.click('#open-computer');
    await camera.see('document.querySelector("aside canvas")');
    await Bun.sleep(4000);
    await camera.take('browser', { cut: upTo('aside figure') });

    const jonas = await invite(mara);
    const group = new URL(
        await mara.post('/groups', {
            name: 'Gift box',
            nanos: [nanos.Scout, nanos.Ledger, nanos.Pip],
        }),
        ADDRESS,
    ).pathname;
    await mara.post(`${group}/messages`, {
        message: ASKED.box,
        mentions: [nanos.Scout, nanos.Ledger],
    });
    await settle(mara);
    await jonas.post(`${group}/messages`, { message: ASKED.text, mentions: [nanos.Pip] });
    await settle(mara);

    await say(mara, nanos.Ledger, ASKED.costs);
    await camera.openChat(`/nanos/${nanos.Ledger}`, ASKED.costs, { width: 980 });
    await camera.take('chat');

    const groupHeight = await camera.openChat(group, ASKED.box, { width: 480 });
    await camera.take('group');

    const { pages } = await mara.props<{ pages: { id: number }[] }>(`/nanos/${nanos.Ledger}`);
    await camera.open(`/pages/${pages[0]?.id}`, { width: 480, height: groupHeight });
    await camera.take('page');

    await say(mara, nanos.Ledger, ASKED.refund);
    await camera.openChat(`/nanos/${nanos.Ledger}`, ASKED.refund, { width: 640 });
    await camera.take('approval', { cut: QUESTION, margin: 16 });

    const board = await planWork(mara);
    await camera.open(board, { width: 1400, height: 480 });
    await camera.take('tasks');

    await openAnApp(camera, mara, nanos.Scout);
}

/** An artifact that opens like any other app, and where it's pinned. Last, because it's in the list after this. */
async function openAnApp(camera: Camera, mara: Person, nano: number) {
    await say(mara, nano, ASKED.tasting);

    const { pages } = await mara.props<{ pages: { id: number }[] }>(`/nanos/${nano}`);
    const phone = { width: 390, height: 780, phone: true };
    await mara.post(`/pages/${pages[0]?.id}/pin`);
    await camera.open('/', phone);
    await camera.see(
        `document.querySelector('a[href="/pages/${pages[0]?.id}/app"] img')?.complete`,
    );
    await camera.take('phone-list');
    await camera.open(`/pages/${pages[0]?.id}/app`, phone);
    await camera.see('document.querySelector("iframe")');
    await Bun.sleep(1500);
    await camera.take('phone-app');
}

/** The window down to the end of this. */
function upTo(selector: string): string {
    return `({ x: 0, y: 0, width: innerWidth, height: document.querySelector('${selector}').getBoundingClientRect().bottom + 16 })`;
}

async function signUp(): Promise<Person> {
    const mara = new Person(ADDRESS);
    const password = crypto.randomUUID();

    await mara.props('/register');
    await mara.post('/register', {
        name: 'Mara Lindqvist',
        email: 'mara@example.com',
        password,
    });
    await mara.post('/settings/timezone', { timezone: ZONE }, 'PUT');
    // The pictures show cards, and a new account is on Auto...
    await mara.post('/settings/approvals', { mode: 'ask' }, 'PUT');
    // The pictures are of an install that's set up, and until then the start page leads elsewhere...
    await finishSetup(mara);

    const { space } = await mara.props<{ space: { id: number } }>('/');
    await mara.post(`/spaces/${space.id}`, { name: 'Halden Coffee' }, 'PATCH');

    return mara;
}

async function hire(mara: Person): Promise<Record<Name, number>> {
    const { space } = await mara.props<{ space: { id: number } }>('/');

    const add = (name: Name) => mara.post('/nanos', { space_id: space.id, name, ...NANOS[name] });

    // One by one, because the sidebar keeps their order...
    await add('Pip');
    await add('Scout');
    await add('Ledger');

    const { crew } = await mara.props<Crew>('/');

    return Object.fromEntries(crew.map(({ name, id }) => [name, id])) as Record<Name, number>;
}

/** Connect the made-up mail service. Reading is always fine, and sending isn't. */
async function connectMail(mara: Person, nanos: number[]) {
    await mara.post('/settings/connections', {
        name: 'Mail',
        address: new URL('/mail', services.url).href,
        sign_in: 'none',
        nano_ids: nanos,
    });

    const { servers } = await mara.props<{ servers: { id: number }[] }>('/settings/connections');
    const path = `/settings/connections/${servers[0]?.id}`;
    const { tools } = await mara.props<{
        tools: { id: number; name: string; fingerprint: string }[];
    }>(path);

    await Promise.all(
        tools.map(({ id, name, fingerprint }) =>
            mara.post(
                `${path}/tools`,
                { tools: [{ id, fingerprint }], rule: name === 'list_emails' ? 'allow' : 'ask' },
                'PUT',
            ),
        ),
    );
}

/** Run the supplier's shop on the nano's computer, under a name that leads nowhere else. */
async function openShop(mara: Person, nano: number) {
    await mara.post(`/nanos/${nano}/computer`, { on: true }, 'PUT');

    const [container = ''] = computers();
    const start = `
        # Chromium asks a search engine for its first tab, and nothing here should leave this machine...
        mkdir -p /etc/chromium/policies/managed
        echo '{ "NewTabPageLocation": "http://northerngreens.example/new.html" }' > /etc/chromium/policies/managed/pictures.json
        echo '127.0.0.1 northerngreens.example' >> /etc/hosts
        mkdir /tmp/shop && cd /tmp/shop && cat > index.html || exit 1
        echo '<title>New Tab</title>' > new.html
        nohup python3 -m http.server --bind 127.0.0.1 80 > /dev/null 2>&1 < /dev/null &`;
    const shell = Bun.spawn(['docker', 'exec', '-i', '-u', 'root', container, 'sh', '-c', start], {
        stdin: new Blob([SHOP]),
        stderr: 'inherit',
    });

    if ((await shell.exited) !== 0) {
        throw new Error('The shop doesn’t open.');
    }
}

/** The containers this install made, by its own database. */
function computers(): string[] {
    const path = join(folder, 'storage/app/database.sqlite');

    if (!existsSync(path)) {
        return [];
    }

    using database = new Database(path, { readonly: true });

    return database
        .query<{ sandbox: string }, []>('select sandbox from computers')
        .all()
        .map(({ sandbox }) => sandbox);
}

async function removeComputers() {
    const names = computers();
    const docker = (...words: string[]) =>
        Bun.spawn(['docker', ...words], { stdout: 'ignore' }).exited;

    await Promise.all(names.map((name) => docker('rm', '--force', '--volumes', name)));
    await Promise.all(
        names.map((name) =>
            docker(
                'volume',
                'rm',
                '--force',
                name,
                `${name}-home`,
                `${name}-profile`,
                `${name}-browser`,
                `${name}-tailscale`,
            ),
        ),
    );
}

async function say(person: Person, nano: number, message: string) {
    await person.post(`/nanos/${nano}/messages`, { message });
    await settle(person);
}

/** Say yes to what a nano asks. */
async function allow(person: Person, nano: number) {
    const { chat } = await person.props<{ chat: { cards: Waiting[] } }>(`/nanos/${nano}`);
    const [card] = chat.cards;

    if (!card) {
        throw new Error('It doesn’t ask anything.');
    }

    await person.post(`/nanos/${nano}/approvals`, {
        message_id: card.message_id,
        calls: card.questions.map(({ id }) => id),
        approve: true,
    });
    await settle(person);
}

/** Fill the board, and give back where it is. */
async function planWork(mara: Person): Promise<string> {
    const { space } = await mara.props<{ space: { id: number } }>('/');
    const path = `/spaces/${space.id}/tasks`;

    // One by one, because a column keeps their order...
    await TASKS.reduce(
        (before, task) => before.then(() => plan(mara, path, task)),
        Promise.resolve(),
    );

    return path;
}

async function plan(mara: Person, path: string, task: (typeof TASKS)[number]) {
    const { title, status, who, priority = 'normal', days } = task;
    const { people } = await mara.props<Board>(path);
    const person = people.find(({ name }) => name.startsWith(who));
    await mara.post(path, { title, status, doer: `person-${person?.id}` });

    const { board } = await mara.props<Board>(path);
    const made = board.columns.flatMap(({ tasks }) => tasks).find((one) => one.title === title);
    const due = days === undefined ? null : new Date(Date.now() + days * 86_400_000);

    await mara.post(
        `/tasks/${made?.id}`,
        { version: made?.version, priority, due_on: due && due.toISOString().slice(0, 10) },
        'PATCH',
    );
}

/** Wait until every nano is done or needs an answer. */
async function settle(person: Person) {
    for (let quiet = 0, tries = 0; quiet < 3; tries++) {
        const { crew, groups } = await person.props<Crew>('/settings/general');
        const isBusy =
            crew.some(({ status }) => status === 'working') ||
            groups.some(({ working }) => working);

        if (tries > 300) {
            throw new Error('The nanos never finish.');
        }

        quiet = isBusy ? 0 : quiet + 1;
        await Bun.sleep(300);
    }
}

async function invite(mara: Person): Promise<Person> {
    const { space } = await mara.props<{ space: { id: number } }>('/');
    const { link } = await mara.ask<{ link: string }>(`/spaces/${space.id}/invites`);
    const jonas = new Person(ADDRESS);
    const password = crypto.randomUUID();

    await jonas.props('/invite');
    await jonas.post('/invite', { token: new URL(link).hash.slice(1) });
    await jonas.post('/invite/account', {
        name: 'Jonas Weber',
        email: 'jonas@example.com',
        password,
    });
    await finishSetup(jonas);

    return jonas;
}

async function finishSetup(person: Person): Promise<void> {
    await person.post('/welcome', {}, 'DELETE');
    await person.post('/setup', {}, 'DELETE');
}
