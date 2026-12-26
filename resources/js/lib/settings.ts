/** Part of a tab, with a page of its own. */
interface Section {
    href: string;
    label: string;
}

interface Tab {
    label: string;
    /** The first one is what the tab opens. */
    sections: [Section, ...Section[]];
}

interface Group {
    title: string;
    tabs: Tab[];
    /** For what counts for the whole install, which only whoever runs it sees. */
    forOwner?: boolean;
}

const tab = (label: string, href: string): Tab => ({ label, sections: [{ href, label }] });

/** Add a settings page here, and its route in `src/routes/web.rs`. Think twice before it gets a tab of its own. */
const GROUPS: Group[] = [
    {
        title: 'You',
        tabs: [
            {
                label: 'General',
                sections: [
                    { href: '/settings/general', label: 'General' },
                    { href: '/settings/privacy', label: 'Privacy' },
                ],
            },
            tab('Login', '/settings/login'),
        ],
    },
    {
        title: 'Your nanos',
        tabs: [
            {
                label: 'Models',
                sections: [
                    { href: '/settings/models', label: 'Models' },
                    { href: '/settings/voice', label: 'Voice' },
                ],
            },
            {
                label: 'Apps',
                sections: [
                    { href: '/settings/connections', label: 'Apps' },
                    { href: '/settings/keychain', label: 'Keychain' },
                    { href: '/settings/coding', label: 'Coding' },
                    { href: '/settings/search', label: 'Web search' },
                    { href: '/settings/meetings', label: 'Meetings' },
                    { href: '/settings/calls', label: 'Calls' },
                ],
            },
            tab('Approvals', '/settings/approvals'),
            tab('Skills', '/settings/skills'),
            tab('Messaging', '/settings/messaging'),
            tab('Usage', '/settings/usage'),
        ],
    },
    {
        title: 'Space',
        tabs: [
            {
                label: 'People and memory',
                sections: [
                    { href: '/settings/space', label: 'People' },
                    { href: '/settings/memory', label: 'Memory' },
                ],
            },
        ],
    },
    {
        title: 'This install',
        forOwner: true,
        tabs: [
            {
                label: 'Server',
                sections: [
                    { href: '/settings/computers', label: 'Computers' },
                    { href: '/settings/backups', label: 'Backups' },
                    { href: '/settings/sso', label: 'Single sign-on' },
                ],
            },
        ],
    },
];

export function settingsFor(runsInstall: boolean): Group[] {
    return GROUPS.filter(({ forOwner }) => !forOwner || runsInstall);
}

const pathOf = (url: string) => url.split(/[?#]/)[0] ?? '';

export function isSettings(url: string): boolean {
    return /^\/settings(\/|$)/.test(pathOf(url));
}

/** Where all the settings are. On a phone it's only their list, and elsewhere the first of them is beside it. */
export function isSettingsStart(url: string): boolean {
    return pathOf(url) === '/settings';
}

/** The tab an address is in, also when it's of something in there, like one app. */
export function tabAt(url: string): Tab | undefined {
    const path = isSettingsStart(url) ? '/settings/general' : pathOf(url);

    return GROUPS.flatMap(({ tabs }) => tabs).find(({ sections }) =>
        sections.some(({ href }) => path === href || path.startsWith(`${href}/`)),
    );
}

/** What to choose from above a page. Nothing where there's only one, or further inside, with a way back. */
export function sectionsAt(url: string): (Section & { isOpen: boolean })[] {
    const path = pathOf(url);
    const sections = tabAt(url)?.sections ?? [];

    return sections.length > 1 && sections.some(({ href }) => href === path)
        ? sections.map((section) => ({ ...section, isOpen: section.href === path }))
        : [];
}
