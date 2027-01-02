import {
    DownloadIcon,
    EllipsisIcon,
    EllipsisVerticalIcon,
    MenuIcon,
    ShareIcon,
    SquarePlusIcon,
} from 'lucide-react';
import type { ReactNode } from 'react';

import type { Way } from '@/lib/install';

interface Step {
    text: string;
    /** What they'll see there, for whoever looks for a picture and not a word. */
    drawing?: ReactNode;
}

const SHARE = <Drawn icon={<ShareIcon />} />;
const DOTS = <Drawn icon={<EllipsisVerticalIcon />} />;
const ADD = { text: 'Tap Add.', drawing: <Drawn label="Add" /> };
const TO_HOME_SCREEN = {
    text: 'Scroll down and tap Add to Home Screen.',
    drawing: <Drawn label="Add to Home Screen" icon={<SquarePlusIcon />} />,
};
const OPEN = { text: 'Open Nanocrew from your Home Screen and log in.' };
const EDIT_ACTIONS =
    'Is Add to Home Screen missing? Tap Edit Actions at the end of that list. If another app showed you this page, open it in Safari first.';
const TAKE_SAFARI =
    'Is Add to Home Screen missing? Open this address in Safari, and look here again.';

const THERE_ALREADY = 'If Nanocrew is installed already, the address bar offers to open it.';

/** The words are those on the screen, as each maker's own help has them. */
const GUIDES: Partial<Record<Way, { steps: Step[]; more?: string }>> = {
    iphone: {
        steps: [
            {
                text: 'Tap the button with three dots, then Share. If Safari shows Share right away, tap that.',
                drawing: (
                    <>
                        <Drawn icon={<EllipsisIcon />} />
                        <Drawn label="Share" icon={<ShareIcon />} />
                    </>
                ),
            },
            TO_HOME_SCREEN,
            {
                text: 'Leave Open as Web App on, and tap Add.',
                drawing: (
                    <>
                        <Drawn label="Open as Web App" icon={<TurnedOn />} />
                        {ADD.drawing}
                    </>
                ),
            },
            OPEN,
        ],
        more: EDIT_ACTIONS,
    },
    'iphone-old': {
        steps: [
            { text: 'Tap Share, the square with an arrow.', drawing: SHARE },
            TO_HOME_SCREEN,
            ADD,
            OPEN,
        ],
        more: EDIT_ACTIONS,
    },
    'iphone-chrome': {
        steps: [
            { text: 'Tap Share, on the right of the address bar.', drawing: SHARE },
            TO_HOME_SCREEN,
            ADD,
            OPEN,
        ],
        more: TAKE_SAFARI,
    },
    'iphone-firefox': {
        steps: [
            { text: 'Tap Share in the address bar.', drawing: SHARE },
            TO_HOME_SCREEN,
            ADD,
            OPEN,
        ],
        more: TAKE_SAFARI,
    },
    android: {
        steps: [
            { text: 'Tap the three dots beside the address bar.', drawing: DOTS },
            { text: 'Tap Install and create shortcut. Some versions call it Add to Home screen.' },
            { text: 'Tap Install.', drawing: <Drawn label="Install" /> },
        ],
    },
    'android-edge': {
        steps: [
            { text: 'Open the menu.', drawing: <Drawn icon={<MenuIcon />} /> },
            { text: 'Tap Add to phone, then Install.' },
        ],
    },
    'android-firefox': {
        steps: [
            { text: 'Tap the three dots beside the address bar.', drawing: DOTS },
            { text: 'Tap Install. Some versions call it Add app to Home screen, under More.' },
        ],
    },
    'android-samsung': {
        steps: [
            { text: 'Open the menu with three lines.', drawing: <Drawn icon={<MenuIcon />} /> },
            { text: 'Tap Add page to, then Home screen.' },
        ],
    },
    mac: {
        steps: [
            { text: 'In the menu bar, choose File, then Add to Dock.' },
            { text: 'Click Add.', drawing: <Drawn label="Add" /> },
        ],
        more: 'This needs macOS Sonoma or newer.',
    },
    chrome: {
        steps: [
            {
                text: 'Click the install icon in the address bar. If there’s none, open the menu with three dots, then Cast, save, and share, then Install page as app.',
                drawing: <Drawn icon={<DownloadIcon />} />,
            },
            { text: 'Click Install.', drawing: <Drawn label="Install" /> },
        ],
        more: THERE_ALREADY,
    },
    edge: {
        steps: [
            {
                text: 'Click App available in the address bar. If it isn’t there, open the menu with three dots, then More tools, Apps, and Install this site as an app.',
            },
            { text: 'Click Install.', drawing: <Drawn label="Install" /> },
        ],
        more: THERE_ALREADY,
    },
    firefox: {
        steps: [{ text: 'Click the web apps icon in the address bar, then Add to taskbar.' }],
    },
};

/** `app` is what an artifact is called, if it isn't about Nanocrew. */
export default function Steps({ way, app }: { way: Way; app?: string }) {
    const guide = GUIDES[way];
    const more = app && guide?.more === THERE_ALREADY ? undefined : guide?.more;

    return (
        guide && (
            <>
                <ol className="list-decimal space-y-3 pl-5 text-body marker:text-muted-foreground">
                    {guide.steps.map(({ text, drawing }) => (
                        <li key={text}>
                            {app && text === OPEN.text
                                ? `Open ${app} from your Home Screen.`
                                : text}
                            {drawing && (
                                <span aria-hidden="true" className="mt-2 flex flex-wrap gap-2">
                                    {drawing}
                                </span>
                            )}
                        </li>
                    ))}
                </ol>
                {more && <p className="text-body-sm text-muted-foreground">{more}</p>}
            </>
        )
    );
}

/** A control as a phone shows it, in our own style. It looks like one, but the text says what to do. */
function Drawn({ label, icon }: { label?: string; icon?: ReactNode }) {
    return (
        <span className="inline-flex h-9 min-w-9 items-center justify-center gap-2 rounded-full border bg-muted px-3 text-body-sm font-medium [&_svg]:size-4">
            {label}
            {icon}
        </span>
    );
}

function TurnedOn() {
    return (
        <span className="flex h-4 w-7 justify-end rounded-full bg-primary p-0.5">
            <span className="size-3 rounded-full bg-background" />
        </span>
    );
}
