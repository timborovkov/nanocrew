import type { SkillChoice } from '@/lib/types';

/** Something to do right away, picked with `/` like a skill. Nothing of it goes to the nano. */
export interface Command {
    name: string;
    /** What it does. */
    description: string;
    run: () => void;
}

export function isCommand(choice: SkillChoice | Command): choice is Command {
    return 'run' in choice;
}

/** All there is to pick. A skill that was given a command's name stands in its place. */
export function choicesOf(skills: SkillChoice[], commands: Command[]): (SkillChoice | Command)[] {
    const taken = new Set(skills.map(({ name }) => name));

    return [...skills, ...commands.filter(({ name }) => !taken.has(name))];
}

/** The command that a message is, if it's nothing else. With more words it's for the nano. */
export function commandIn(text: string, choices: (SkillChoice | Command)[]): Command | undefined {
    const typed = text.trim().toLowerCase();

    return choices.filter(isCommand).find(({ name }) => typed === `/${name}`);
}
