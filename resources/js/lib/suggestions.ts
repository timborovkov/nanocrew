/** By the role of a starter. They work without internet access and without any connected app. */
const BY_ROLE: Record<string, string[]> = {
    'note keeper': [
        'Turn this into a tidy note: ',
        'Ask me what happened today, then write it down as a note.',
        'Set up a folder for my notes, and tell me how you’ll sort them.',
    ],
    editor: [
        'Make this shorter and clearer, but keep my tone: ',
        'Help me write a friendly message that says no to an invitation.',
        'Suggest three subject lines for this email: ',
    ],
    coder: [
        'Look at what’s installed on your computer, and tell me what you can build with it.',
        'Write a small script that sorts the files in a folder by type, and test it.',
        'Explain what this code does, step by step: ',
    ],
    planner: [
        'Ask me what I have to do this week, then put it in order.',
        'Tell me which three of these matter most, and why: ',
        'Break this into small steps I can start today: ',
    ],
    manager: [
        'Which nanos are there, and what is each one good at?',
        'Ask me about my work, then suggest a small team for it.',
        'Plan how you would split this up between nanos: ',
    ],
};

const FOR_ANYONE = [
    'What can you help me with? Give me three examples.',
    'Ask me three questions about my work, and remember the answers.',
    'Help me turn this idea into a plan: ',
];

/** A few first messages for a new nano. One that ends in a space is for them to finish. */
export function suggestionsFor(role: string): string[] {
    return BY_ROLE[role.trim().toLowerCase()] ?? FOR_ANYONE;
}

/** How one looks on its button. */
export function shownSuggestion(text: string): string {
    return text.endsWith(' ') ? `${text.trimEnd().replace(/:$/, '')}…` : text;
}

/** Whether one can go in the message box: into an empty one, or in place of another nobody changed. */
export function canFill(written: string, suggestions: string[]): boolean {
    return written.trim() === '' || suggestions.includes(written);
}
