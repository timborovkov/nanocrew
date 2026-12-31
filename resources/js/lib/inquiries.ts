import type { InquiryField, InquiryForm, Question } from '@/lib/types';

/** One field that a server wants filled in, and where its answer goes. */
export interface Slot {
    id: string;
    call: string;
    form: string;
    field: InquiryField;
}

/** What's in each field so far, by the ID of its slot. Only a field for several has more than one. */
export type Values = Readonly<Record<string, string[]>>;

export interface Filled {
    call: string;
    form: string;
    field: string;
    value: string;
}

/** More than these are easier to pick from a list. */
const MOST_BUTTONS = 6;

export function slotsOf(call: string, form: InquiryForm): Slot[] {
    return form.fields.map((field) => ({
        id: JSON.stringify([call, form.key, field.name]),
        call,
        form: form.key,
        field,
    }));
}

export function slotsIn(asked: Question[]): Slot[] {
    return asked.flatMap(({ id, inquiry }) => (inquiry ?? []).flatMap((form) => slotsOf(id, form)));
}

/** The one field that a single click can answer, if that's all there is to answer. */
export function oneClick(slots: Slot[]) {
    const [slot] = slots;
    const field = slot?.field;

    return slots.length === 1 &&
        slot &&
        field?.kind === 'one' &&
        field.options.length <= MOST_BUTTONS
        ? { slot, options: field.options }
        : undefined;
}

/** What the server gets. A switch that nobody touched is a no. */
export function filledFrom(slots: Slot[], values: Values): Filled[] {
    return slots.flatMap(({ id, call, form, field }) => {
        const given = values[id] ?? (field.kind === 'yes_no' ? ['false'] : []);

        return given.map((value) => ({ call, form, field: field.name, value }));
    });
}

/** Whether something can be typed, so people should think of who gets it. */
export function isTyped({ field }: Slot): boolean {
    return field.kind === 'text' || field.kind === 'number';
}
