import type { ReactNode } from 'react';

import type { Character as Name } from '@/lib/characters';

/** The eyes and what's between them, the same distance apart on every head. */
function Eyes({ y = 56, apart = 15, size = 4.5 }: { y?: number; apart?: number; size?: number }) {
    return (
        <g className="character-eyes">
            <circle className="face-ink" cx={50 - apart} cy={y} r={size} />
            <circle className="face-ink" cx={50 + apart} cy={y} r={size} />
        </g>
    );
}

function Smile({ y = 66, wide = 6 }: { y?: number; wide?: number }) {
    return (
        <path
            className="face-line"
            d={`M${50 - wide} ${y}q${wide} ${wide} ${wide * 2} 0`}
            fill="none"
            strokeWidth="3"
            strokeLinecap="round"
        />
    );
}

/** Each looks out over the lower edge of its tile, in the light, the dark and the ink of its colour. */
const DRAWINGS: Record<Name, ReactNode> = {
    robot: (
        <>
            <path className="face-line" d="M50 30V18" strokeWidth="4" strokeLinecap="round" />
            <circle className="face-deep" cx="50" cy="15" r="6" />
            <rect className="face-deep" x="13" y="48" width="74" height="18" rx="7" />
            <rect className="face-light" x="20" y="28" width="60" height="52" rx="16" />
            <rect className="face-ink" x="28" y="42" width="44" height="22" rx="11" />
            <g className="character-eyes">
                <circle className="face-light" cx="40" cy="53" r="4.5" />
                <circle className="face-light" cx="60" cy="53" r="4.5" />
            </g>
            <path className="face-deep" d="M42 69h16v4H42z" />
            <path className="face-deep" d="M26 100c0-10 10-14 24-14s24 4 24 14z" />
        </>
    ),
    cat: (
        <>
            <path
                className="face-deep"
                d="M20 58V22c0-3 3-4 5-2l18 16zM80 58V22c0-3-3-4-5-2L57 36z"
            />
            <path
                className="face-light"
                d="M18 60c0-18 14-28 32-28s32 10 32 28-13 27-32 27-32-9-32-27z"
            />
            <Eyes y={57} />
            <path className="face-deep" d="M45 64h10l-5 5z" />
            <Smile y={71} wide={5} />
            <path
                className="face-line"
                d="M10 62l13 2M10 72l13-2M90 62l-13 2M90 72l-13-2"
                strokeWidth="2.5"
                strokeLinecap="round"
            />
        </>
    ),
    fox: (
        <>
            <path
                className="face-deep"
                d="M16 20c0-4 4-5 7-3l22 18H55l22-18c3-2 7-1 7 3v32c0 18-17 36-34 40-17-4-34-22-34-40z"
            />
            <path
                className="face-light"
                d="M16 52c14-2 27 6 34 26 7-20 20-28 34-26 0 18-17 36-34 40-17-4-34-22-34-40z"
            />
            <Eyes y={53} apart={16} />
            <ellipse className="face-ink" cx="50" cy="80" rx="7" ry="5" />
        </>
    ),
    bear: (
        <>
            <circle className="face-deep" cx="25" cy="32" r="14" />
            <circle className="face-deep" cx="75" cy="32" r="14" />
            <circle className="face-light" cx="25" cy="32" r="6" />
            <circle className="face-light" cx="75" cy="32" r="6" />
            <circle className="face-deep" cx="50" cy="58" r="35" />
            <ellipse className="face-light" cx="50" cy="70" rx="18" ry="14" />
            <Eyes y={50} />
            <ellipse className="face-ink" cx="50" cy="64" rx="6" ry="4.5" />
            <Smile y={72} wide={5} />
        </>
    ),
    owl: (
        <>
            <path
                className="face-deep"
                d="M18 22c12 0 20 5 32 5s20-5 32-5v44c0 20-14 34-32 34S18 86 18 66z"
            />
            <circle className="face-light" cx="35" cy="50" r="16" />
            <circle className="face-light" cx="65" cy="50" r="16" />
            <Eyes y={50} apart={14} size={7} />
            <path className="face-ink" d="M44 60h12l-6 11z" />
        </>
    ),
    frog: (
        <>
            <circle className="face-deep" cx="29" cy="34" r="16" />
            <circle className="face-deep" cx="71" cy="34" r="16" />
            <path
                className="face-deep"
                d="M12 64c0-18 16-28 38-28s38 10 38 28-16 26-38 26-38-8-38-26z"
            />
            <circle className="face-light" cx="29" cy="33" r="10" />
            <circle className="face-light" cx="71" cy="33" r="10" />
            <Eyes y={34} apart={21} size={5} />
            <path
                className="face-smile"
                d="M28 66q22 16 44 0"
                fill="none"
                strokeWidth="4"
                strokeLinecap="round"
            />
        </>
    ),
    rabbit: (
        <>
            <rect className="face-light" x="27" y="4" width="17" height="48" rx="8.5" />
            <rect className="face-light" x="56" y="4" width="17" height="48" rx="8.5" />
            <rect className="face-deep" x="32" y="11" width="7" height="32" rx="3.5" />
            <rect className="face-deep" x="61" y="11" width="7" height="32" rx="3.5" />
            <ellipse className="face-light" cx="50" cy="64" rx="31" ry="28" />
            <Eyes y={60} />
            <path className="face-deep" d="M45 68h10l-5 5z" />
            <Smile y={75} wide={5} />
        </>
    ),
    panda: (
        <>
            <circle className="face-ink" cx="24" cy="31" r="14" />
            <circle className="face-ink" cx="76" cy="31" r="14" />
            <circle className="face-light" cx="50" cy="58" r="35" />
            <ellipse
                className="face-ink"
                cx="34"
                cy="55"
                rx="10"
                ry="12"
                transform="rotate(25 34 55)"
            />
            <ellipse
                className="face-ink"
                cx="66"
                cy="55"
                rx="10"
                ry="12"
                transform="rotate(-25 66 55)"
            />
            <g className="character-eyes">
                <circle className="face-light" cx="36" cy="54" r="4" />
                <circle className="face-light" cx="64" cy="54" r="4" />
            </g>
            <ellipse className="face-deep" cx="50" cy="68" rx="6" ry="4.5" />
            <Smile y={75} wide={5} />
        </>
    ),
    ghost: (
        <>
            <path
                className="face-light"
                d="M20 50c0-20 13-34 30-34s30 14 30 34v38l-10-8-10 9-10-9-10 9-10-9-10 8z"
            />
            <Eyes y={48} apart={12} size={5.5} />
            <ellipse className="face-deep" cx="50" cy="62" rx="5" ry="6" />
        </>
    ),
    octopus: (
        <>
            <path
                className="face-deep"
                d="M22 46c0-19 12-31 28-31s28 12 28 31c0 10-3 15-3 20 0 8 13 6 13 14 0 7-14 7-19-1-3 12-15 12-19 2-4 10-16 10-19-2-5 8-19 8-19 1 0-8 13-6 13-14 0-5-3-10-3-20z"
            />
            <circle className="face-light" cx="38" cy="46" r="9" />
            <circle className="face-light" cx="62" cy="46" r="9" />
            <Eyes y={47} apart={12} size={4.5} />
            <path
                className="face-smile"
                d="M43 61q7 6 14 0"
                fill="none"
                strokeWidth="3.5"
                strokeLinecap="round"
            />
        </>
    ),
    penguin: (
        <>
            <path className="face-ink" d="M17 60c0-26 13-44 33-44s33 18 33 44v40H17z" />
            <path
                className="face-light"
                d="M50 40c6-9 24-6 24 12 0 10-5 16-5 24 0 14-8 24-19 24s-19-10-19-24c0-8-5-14-5-24 0-18 18-21 24-12z"
            />
            <Eyes y={52} apart={13} />
            <path className="face-deep" d="M41 60q9-6 18 0l-9 11z" />
        </>
    ),
    alien: (
        <>
            <path
                className="face-line"
                d="M36 28L27 13M64 28l9-15"
                strokeWidth="4"
                strokeLinecap="round"
            />
            <circle className="face-deep" cx="26" cy="12" r="6" />
            <circle className="face-deep" cx="74" cy="12" r="6" />
            <path
                className="face-light"
                d="M15 52c0-18 15-29 35-29s35 11 35 29c0 20-19 38-35 38S15 72 15 52z"
            />
            <g className="character-eyes">
                <ellipse
                    className="face-ink"
                    cx="34"
                    cy="55"
                    rx="9"
                    ry="12"
                    transform="rotate(-24 34 55)"
                />
                <ellipse
                    className="face-ink"
                    cx="66"
                    cy="55"
                    rx="9"
                    ry="12"
                    transform="rotate(24 66 55)"
                />
                <circle className="face-light" cx="37" cy="50" r="3" />
                <circle className="face-light" cx="63" cy="50" r="3" />
            </g>
            <Smile y={75} wide={5} />
        </>
    ),
};

/** One of the drawn pictures to pick for a nano. */
export default function Character({ name }: { name: Name }) {
    return (
        <svg viewBox="0 0 100 100" aria-hidden="true" className="size-full">
            {DRAWINGS[name]}
        </svg>
    );
}
