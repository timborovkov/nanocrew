/** Has someone show that it's them, and then does this. */
export type Confirm = (then: () => void) => void;

/**
 * Do something that the server may only do once they showed that it's them. `act` gets what to call when it
 * says so, which has them do that and then does it all again.
 */
export function withConfirm(confirm: Confirm, act: (ask: () => void) => void): void {
    act(() => confirm(() => withConfirm(confirm, act)));
}
