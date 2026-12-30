import { isConnected } from '@/lib/connections';
import type { App } from '@/lib/connections';
import { setUpOf } from '@/lib/registrars';
import type { Registrar } from '@/lib/registrars';
import type { Connection, MainModel, PictureModel, Server } from '@/lib/types';

/** The parts of the welcome, in their order. Someone only gets the ones that are for them. */
export type Step = 'model' | 'defaults' | 'computer' | 'apps' | 'nano';

/** Whether nanos' computers can work, for whoever runs the install. */
export interface ComputerCheck {
    /** Where they run, in words. */
    place: string;
    works: boolean;
    /** Why they don't, and what to do. */
    problem: string | null;
    has_internet: boolean;
    /** Whether they run on the server itself, where an environment variable turns the internet on. */
    is_here: boolean;
}

export interface WelcomeProps {
    step: Step;
    steps: Step[];
    connections: Connection[];
    pictureModel: PictureModel | null;
    chatGptRefusal: string | null;
    chatGptReturnsHere: boolean;
    /** The model that just answered a test, once there was one. */
    modelAnswered: string | null;
    /** Only on its own step, and it comes after the page. */
    computer?: ComputerCheck;
    apps: App[];
    servers: Server[];
    registrars: Registrar[];
    redirectAddress: string;
    isAlone: boolean;
}

/** What someone still has to do, shared with every page. It's null during the welcome, and once they put it away. */
export interface Setup {
    has_model: boolean;
    has_nano: boolean;
    has_app: boolean;
}

export function stepPath(step: Step): string {
    return `/welcome/${step}`;
}

/** Where a step is among someone's own, and what's before and after it. */
export function placeOf(step: Step, steps: Step[]) {
    // One that was just finished may be gone from the list...
    const at = Math.max(0, steps.indexOf(step));

    return { number: at + 1, of: steps.length, before: steps[at - 1], after: steps[at + 1] };
}

/** One line of what's left to do, in the sidebar. */
interface ToDo {
    key: 'model' | 'nano' | 'app' | 'phone';
    label: string;
    /** Where that's done, or nothing for what opens right there. */
    href?: string;
}

/** How many lines there are at first. */
export const TO_DO = 4;

export function toDo(setup: Setup, isOnPhone: boolean): ToDo[] {
    return [
        ...(setup.has_model
            ? []
            : [{ key: 'model' as const, label: 'Connect a model', href: stepPath('model') }]),
        ...(setup.has_nano
            ? []
            : [{ key: 'nano' as const, label: 'Hire a nano', href: '/nanos/new' }]),
        ...(setup.has_app
            ? []
            : [{ key: 'app' as const, label: 'Connect an app', href: stepPath('apps') }]),
        ...(isOnPhone ? [] : [{ key: 'phone' as const, label: 'Put it on your phone' }]),
    ];
}

/** Apps that many people use, by their ID in `src/services/apps.rs`. */
const WELL_KNOWN = [
    'google-calendar',
    'gmail',
    'notion',
    'slack',
    'todoist',
    'linear',
    'atlassian',
    'calendly',
    'airtable',
];

const OFFERED = 6;

/** The apps to start with: well-known ones that only take a sign-in, and aren't connected yet. */
export function firstApps(
    apps: App[],
    registrars: Registrar[],
    servers: Pick<Server, 'address'>[],
): App[] {
    return WELL_KNOWN.flatMap((id) => apps.find((app) => app.id === id) ?? [])
        .filter((app) => setUpOf(app, registrars) === null && !isConnected(app, servers))
        .slice(0, OFFERED);
}

/** What trying a model costs, before someone does it. */
export function costOfTrying(mainModel: MainModel, connections: Connection[]): string {
    const used = connections.find(({ id }) => id === mainModel.connection_id);

    if (used?.provider === 'chat_gpt') {
        return 'This asks it one short question, which uses a little of your ChatGPT plan.';
    }

    return 'This asks it one short question. The provider may charge a tiny amount for that.';
}
