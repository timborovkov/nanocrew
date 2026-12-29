import { clsx } from 'clsx';
import type { ClassValue } from 'clsx';
import { extendTailwindMerge } from 'tailwind-merge';

/** Our text sizes, from `resources/css/tokens.css`. Unlisted, they'd be taken for text colours. */
const SIZES = ['label', 'body-sm', 'body', 'body-lg', 'heading3', 'heading2', 'heading1', 'title'];

const merge = extendTailwindMerge({ extend: { theme: { text: SIZES } } });

/** Joins class names. Where two set the same thing, the last one wins. */
export function cn(...classes: ClassValue[]): string {
    return merge(clsx(classes));
}
