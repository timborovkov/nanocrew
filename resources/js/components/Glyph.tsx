import type { Color } from '@/lib/types';

interface Props {
    seed: number;
    /** Left out, the seed picks one. */
    color?: Color;
    className?: string;
    busy?: boolean;
}

const FILLS: Record<Color, string> = {
    orange: '#e0643c',
    teal: '#3aa58c',
    blue: '#6d86e0',
    amber: '#c98a1b',
    pink: '#c0609f',
    green: '#74a83f',
};

const COLORS = Object.values(FILLS);

/** A nano's face: a mirrored pixel pattern that is always the same for the same seed. */
export default function Glyph({ seed, color, className = 'size-10', busy = false }: Props) {
    const fill = color ? FILLS[color] : COLORS[seed % COLORS.length];

    return (
        <svg
            viewBox="0 0 5 5"
            shapeRendering="crispEdges"
            aria-hidden="true"
            className={`shrink-0 ${className} ${busy ? 'motion-safe:animate-pulse' : ''}`}
        >
            {cellsOf(seed).map(([x, y]) => (
                <rect key={`${x}-${y}`} x={x} y={y} width="1" height="1" fill={fill} />
            ))}
        </svg>
    );
}

function cellsOf(seed: number): [number, number][] {
    let state = Math.imul(seed + 7, 2654435761) >>> 0;
    const cells: [number, number][] = [];

    for (let y = 0; y < 5; y++) {
        for (let x = 0; x < 3; x++) {
            state = (Math.imul(state ^ (state >>> 13), 1274126177) + 12345) >>> 0;

            const isEye = y === 2 && x === 1;
            const isBody = x === 2 && y > 0 && y < 4;

            if (!isEye && (isBody || state % 100 < 55)) {
                cells.push([x, y]);

                if (x < 2) {
                    cells.push([4 - x, y]);
                }
            }
        }
    }

    return cells;
}
