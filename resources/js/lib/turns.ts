/** Someone speaks once it's this loud, even in a room without a sound. */
const QUIETEST_SPEECH = 0.012;
/** And this many times as loud as the room. */
const ABOVE_ROOM = 2.5;
/** A door or a cough is shorter than this, in milliseconds. */
const SPEECH = 200;
/** A pause between two sentences is shorter. */
const PAUSE = 1300;
/** Speech has gaps, so the quietest moment within this time is the room. */
const REMEMBER = 3000;

export interface Turns {
    /** Says when someone begins to speak, and when they've stopped for good. */
    hear: (level: number, now: number) => 'begins' | 'over' | undefined;
    isSpeaking: () => boolean;
}

/** Tell from how loud it is when someone speaks and when they're done. */
export function followTurns(): Turns {
    let lately: { level: number; at: number }[] = [];
    let isSpeaking = false;
    let loudSince: number | undefined;
    let quietSince: number | undefined;

    return {
        hear: (level, now) => {
            lately = [...lately.filter(({ at }) => now - at < REMEMBER), { level, at: now }];

            const room = Math.min(...lately.map((moment) => moment.level));
            const isLoud = level > Math.max(QUIETEST_SPEECH, room * ABOVE_ROOM);

            if (isLoud) {
                loudSince ??= now;
                quietSince = undefined;
            } else {
                loudSince = undefined;
                quietSince ??= now;
            }

            if (!isSpeaking && loudSince !== undefined && now - loudSince >= SPEECH) {
                isSpeaking = true;

                return 'begins';
            }

            if (isSpeaking && quietSince !== undefined && now - quietSince >= PAUSE) {
                isSpeaking = false;

                return 'over';
            }

            return undefined;
        },
        isSpeaking: () => isSpeaking,
    };
}
