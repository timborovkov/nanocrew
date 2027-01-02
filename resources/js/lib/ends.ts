import type { End } from '@/lib/types';

/** When a key ends, or that it should have by now. `of` begins the sentence, as in “Its key”. */
export function endText({ on }: End, of?: string, now = new Date()): string {
    // Without a time, it would be read as midnight in London, which is the day before in America...
    const day = new Date(`${on}T12:00`);
    const isThisYear = day.getFullYear() === now.getFullYear();
    const name = day.toLocaleDateString([], {
        day: 'numeric',
        month: 'long',
        year: isThisYear ? undefined : 'numeric',
    });

    if (isOver(day, now)) {
        return `${of ? `${of} was` : 'Was'} to end on ${name}`;
    }

    return `${of ? `${of} ends` : 'Ends'} on ${name}`;
}

/** The day someone typed, to change it. One that's over can't be saved again. */
export function typedDay(end: End | null | undefined, now = new Date()): string {
    return end?.typed && end.on >= today(now) ? end.on : '';
}

/** Today, as a date field has it. */
export function today(now = new Date()): string {
    const two = (part: number) => String(part).padStart(2, '0');

    return `${now.getFullYear()}-${two(now.getMonth() + 1)}-${two(now.getDate())}`;
}

function isOver(day: Date, now: Date): boolean {
    return day < now && day.toDateString() !== now.toDateString();
}
