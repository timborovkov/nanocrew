import { reveal } from '@/lib/reveal';
import type { ApprovalMode, Question, Rule, RuleTarget } from '@/lib/types';

interface Choice {
    label: string;
    detail: string;
}

export const MODE_IDS: ApprovalMode[] = ['ask', 'auto', 'never'];

export const MODES: Record<ApprovalMode, Choice> = {
    ask: {
        label: 'Ask',
        detail: 'You say yes before a nano runs a command, changes a file or uses the web.',
    },
    auto: {
        label: 'Auto',
        detail: 'A model checks each action against what you asked for. If it isn’t sure, you decide.',
    },
    never: {
        label: 'Never ask',
        detail: 'Nanos act without asking. What they save to memory isn’t checked either, even after reading a web page. Blocks still count.',
    },
};

const TOOLS: Record<string, string> = {
    run_command: 'Run commands',
    write_file: 'Write files',
    edit_file: 'Edit files',
    open_page: 'Open web pages',
    click: 'Click on web pages',
    type_text: 'Type on web pages',
    list_files: 'List files',
    read_file: 'Read files',
    read_page: 'Read the open page',
    take_screenshot: 'Take screenshots',
    remember: 'Save to memory',
    correct_memory: 'Correct its memory',
    forget_memory: 'Delete from memory',
    recall_memory: 'Search its memory',
};

export function toolName(tool: string): string {
    return TOOLS[tool] ?? tool;
}

export function ruleName({ kind, value }: RuleTarget): string {
    return kind === 'tool' ? toolName(value) : value;
}

/** Exactly how much a rule covers, so nobody allows more than they meant to. */
export function ruleScope({ kind, value, effect }: RuleTarget & Pick<Rule, 'effect'>): string {
    if (effect === 'block') {
        return kind === 'site'
            ? `No nano can open ${value} or sites under it in its browser. A command could still reach it.`
            : 'No nano can do this, in any mode.';
    }

    if (kind === 'site') {
        return `Every nano can open pages on ${value}, and click, type and send forms there, without asking.`;
    }

    switch (value) {
        case 'run_command':
            return 'Every nano can run any command without asking. That includes commands that delete its files or send data to the internet.';
        case 'write_file':
        case 'edit_file':
            return 'Every nano can change any file on its computer without asking.';
        default:
            return 'Every nano can do this on any site without asking.';
    }
}

/** What the card asks. */
export function question(asked: Question[]): string {
    const count = asked.length;

    if (asked.every(({ tool }) => tool === 'run_command')) {
        return count === 1 ? 'Run this command?' : `Run these ${count} commands?`;
    }

    if (asked.every(({ tool }) => MEMORY.has(tool))) {
        return count === 1
            ? 'Allow this change to memory?'
            : `Allow these ${count} changes to memory?`;
    }

    return count === 1 ? 'Allow this?' : `Allow these ${count} actions?`;
}

const MEMORY = new Set(['remember', 'correct_memory', 'forget_memory']);

/** Why the owner is asked, once each. A model may have written it, so nothing in it stays hidden. */
export function reasons(asked: Question[]): string[] {
    const given = asked.map(({ tool, reason }) =>
        reason ? reveal(reason) : MEMORY.has(tool) ? OUTSIDE : '',
    );

    return [...new Set(given.filter(Boolean))];
}

const OUTSIDE =
    'This chat has content from outside, such as a file or a web page. Check that this is something you want remembered.';
