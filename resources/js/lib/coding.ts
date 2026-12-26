/** Whether someone's coding agents can work. `offline` means computers have no internet access here. */
export type CodingState = 'offline' | 'none' | 'signed_out' | 'signed_in';

export const CODING_STATES: Record<CodingState, string> = {
    offline: 'No internet access',
    none: 'Not set up',
    signed_out: 'Not signed in',
    signed_in: 'Signed in',
};
