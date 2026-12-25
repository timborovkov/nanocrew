import Glyph from '@/components/Glyph';
import { reveal } from '@/lib/reveal';
import type { Doer, TaskPriority, TaskStatus } from '@/lib/tasks';
import { cn } from '@/lib/utils';

/** Drawn in squares like the nanos' faces, seven by seven. */
const FRAME = ['.#####.', '#.....#', '#.....#', '#.....#', '#.....#', '#.....#', '.#####.'];

const STATUS_SIGNS: Record<TaskStatus, { rows: string[]; color: string }> = {
    todo: { rows: FRAME, color: 'text-faint-foreground' },
    doing: {
        rows: ['.#####.', '#.....#', '#.....#', '#.###.#', '#.###.#', '#.....#', '.#####.'],
        color: 'text-warning',
    },
    review: {
        rows: ['.#####.', '#.....#', '#.#.#.#', '#.#.#.#', '#.....#', '#.....#', '.#####.'],
        color: 'text-status-review',
    },
    done: {
        rows: ['.#####.', '#####.#', '####.##', '#.#.###', '##.####', '#######', '.#####.'],
        color: 'text-status-working',
    },
    wont_do: {
        rows: ['.#####.', '#.....#', '#.....#', '#.###.#', '#.....#', '#.....#', '.#####.'],
        color: 'text-faint-foreground',
    },
};

const PRIORITY_SIGNS: Record<TaskPriority, { rows: string[]; color: string }> = {
    low: {
        rows: ['.......', '.......', '##...##', '.##.##.', '..###..', '...#...', '.......'],
        color: 'text-faint-foreground',
    },
    normal: {
        rows: ['.......', '.......', '.......', '.#####.', '.......', '.......', '.......'],
        color: 'text-faint-foreground',
    },
    high: {
        rows: ['.......', '...#...', '..###..', '.##.##.', '##...##', '.......', '.......'],
        color: 'text-warning',
    },
    urgent: {
        rows: ['.#####.', '###.###', '###.###', '###.###', '#######', '###.###', '.#####.'],
        color: 'text-destructive',
    },
};

export function StatusSign({ status, className }: { status: TaskStatus; className?: string }) {
    const { rows, color } = STATUS_SIGNS[status];

    return <Pixels rows={rows} className={cn(color, className)} />;
}

export function PrioritySign({
    priority,
    className,
}: {
    priority: TaskPriority;
    className?: string;
}) {
    const { rows, color } = PRIORITY_SIGNS[priority];

    return <Pixels rows={rows} className={cn(color, className)} />;
}

function Pixels({ rows, className }: { rows: string[]; className?: string }) {
    const path = rows
        .flatMap((row, y) => [...row].map((cell, x) => (cell === '#' ? `M${x} ${y}h1v1h-1z` : '')))
        .join('');

    return (
        <svg
            viewBox="0 0 7 7"
            shapeRendering="crispEdges"
            aria-hidden="true"
            className={cn('size-3.5 shrink-0', className)}
        >
            <path d={path} fill="currentColor" />
        </svg>
    );
}

const TINTS = [
    'fill-(--series-1)/20',
    'fill-(--series-2)/20',
    'fill-(--series-3)/20',
    'fill-(--series-4)/25',
    'fill-(--series-5)/25',
    'fill-(--series-6)/20',
];

/** A nano has its pixels. A person has their initials in a circle, always in the same colour. */
export function Face({
    name,
    face,
    className = 'size-5',
}: Pick<Doer, 'name' | 'face'> & { className?: string }) {
    if (face) {
        return <Glyph seed={face.glyph} color={face.color} className={className} />;
    }

    const words = reveal(name).trim().split(/\s+/);
    const initials = [words[0], words.length > 1 ? words.at(-1) : '']
        .map((word) => [...(word ?? '')][0] ?? '')
        .join('');
    const sum = [...name].reduce(
        (total, letter) => (total * 31 + (letter.codePointAt(0) ?? 0)) % 9973,
        7,
    );

    return (
        <svg viewBox="0 0 20 20" aria-hidden="true" className={cn('shrink-0', className)}>
            <circle cx="10" cy="10" r="10" className={TINTS[sum % TINTS.length]} />
            <text
                x="10"
                y="13.1"
                textAnchor="middle"
                fontSize="8.5"
                fontWeight="600"
                className="fill-foreground"
            >
                {initials.toUpperCase()}
            </text>
        </svg>
    );
}
