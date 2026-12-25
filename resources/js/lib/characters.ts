/** The same names as `PICTURES` in `src/models/nano.rs`. */
export const CHARACTERS = [
    'robot',
    'cat',
    'fox',
    'bear',
    'owl',
    'frog',
    'rabbit',
    'panda',
    'ghost',
    'octopus',
    'penguin',
    'alien',
] as const;

export type Character = (typeof CHARACTERS)[number];

export function isCharacter(picture: string | null): picture is Character {
    return CHARACTERS.some((name) => name === picture);
}
