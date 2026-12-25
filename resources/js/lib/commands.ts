import type { SkillChoice } from '@/lib/types';

/** Something to do right away, picked with `/` like a skill. Nothing of it goes to the nano. */
export interface Command {
    name: string;
    /** What it does. */
    description: string;
    run: () => void;
    /** Why it can't be done now. It isn't offered then, and whoever types it all the same reads this. */
    unavailable?: string;
}

/** The panels beside a nano's own chat. */
export const PANEL_IDS = ['computer', 'artifacts', 'memory', 'routines', 'profile'] as const;

/** The commands that only a nano's own chat has, for all other chats. */
export const NOT_HERE: Command[] = ['keep-at-it', 'voice', 'model', ...PANEL_IDS].map((name) => ({
    name,
    description: '',
    run: () => {},
    unavailable: `/${name} doesn’t work here, only in a nano’s main chat.`,
}));

export function isCommand(choice: SkillChoice | Command): choice is Command {
    return 'run' in choice;
}

/** All there is to pick. A skill that was given a command's name stands in its place. */
export function choicesOf(skills: SkillChoice[], commands: Command[]): (SkillChoice | Command)[] {
    const taken = new Set(skills.map(({ name }) => name));

    return [...skills, ...commands.filter(({ name }) => !taken.has(name))];
}

/** What to show in the list. */
export function offered(choices: (SkillChoice | Command)[]): (SkillChoice | Command)[] {
    return choices.filter((choice) => !isCommand(choice) || !choice.unavailable);
}

/** The command that a message is, if it's nothing else. With more words it's for the nano. */
export function commandIn(text: string, choices: (SkillChoice | Command)[]): Command | undefined {
    const typed = text.trim().toLowerCase();

    return choices.filter(isCommand).find(({ name }) => typed === `/${name}`);
}
