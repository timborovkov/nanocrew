import type { Look } from '@/lib/types';

export interface Profile extends Look {
    name: string;
    role: string;
    job: string;
}

/** Starting points for a new nano. All of it can be edited before and after. */
export const STARTERS: [Profile, ...Profile[]] = [
    { name: '', role: '', job: '', color: '#4a5fd0', glyph: 1, picture: 'robot' },
    {
        name: 'Pip',
        role: 'Note keeper',
        job: 'Turn my rough notes into tidy Markdown files in /workspace/notes, one file per topic.\n\nAdd to a file that already covers the topic instead of starting a new one. Keep my wording where it matters, and tell me which files you changed.',
        color: '#0d7a64',
        glyph: 2,
        picture: 'owl',
    },
    {
        name: 'Quill',
        role: 'Editor',
        job: 'Edit what I paste so it reads clearly.\n\nKeep my meaning and my tone. Cut what isn’t needed, prefer short sentences, and never add facts. Give me the edited text first, then the changes worth knowing about.',
        color: '#c2356b',
        glyph: 5,
        picture: 'cat',
    },
    {
        name: 'Bolt',
        role: 'Coder',
        job: 'Write and fix small scripts and programs in /workspace.\n\nRead what’s there before you change it. Keep changes small, run the code to check that it works, and tell me what you ran and what you couldn’t check.',
        color: '#8b5cf6',
        glyph: 9,
        picture: 'octopus',
    },
    {
        name: 'Juno',
        role: 'Planner',
        job: 'Help me plan my week.\n\nKeep my open tasks in /workspace/tasks.md. When I mention something I need to do, add it. When I ask what’s next, give me the three things that matter most and why.',
        color: '#c98a1b',
        glyph: 11,
        picture: 'fox',
    },
    {
        name: 'Mira',
        role: 'Manager',
        job: 'Lead a team of nanos for me.\n\nWhen I give you a goal, look at which nanos there are and split the work between them. If nobody fits, make a new nano with clear instructions for one kind of work. Tell each what you expect, check what comes back, and ask again when it isn’t good enough.\n\nKeep the team small, and archive a nano when its work is done. Tell me who does what, and give me one answer in the end instead of everyone’s.',
        color: '#74a83f',
        glyph: 7,
        picture: 'bear',
    },
];

const LOOK = ['color', 'glyph', 'picture'] as const;

/** Move to another starting point, but keep every part they already wrote themselves. */
export function switchStarter(current: Profile, from: Profile, to: Profile): Profile {
    const lookKept = LOOK.some((part) => current[part] !== from[part]);

    const { color, glyph, picture } = lookKept ? current : to;

    return {
        name: current.name === from.name ? to.name : current.name,
        role: current.role === from.role ? to.role : current.role,
        job: current.job === from.job ? to.job : current.job,
        color,
        glyph,
        picture,
    };
}
