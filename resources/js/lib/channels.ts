import type { MailAccount } from '@/components/messaging/types';

export interface ChannelState {
    isSetUp: boolean;
    isLinked: boolean;
    /** Something doesn't work, or waits for them. */
    needsYou: boolean;
}

/** What a closed row says about a way to write to nanos. */
export function channelStatus({ isSetUp, isLinked, needsYou }: ChannelState): string {
    if (needsYou) {
        return 'Needs you';
    }

    if (!isSetUp) {
        return 'Not set up';
    }

    return isLinked ? 'Linked' : 'Not linked';
}

/** Whether some mail of theirs didn't get to a nano, or waits for them to look at it. */
export function mailWaits(
    account: Pick<MailAccount, 'waiting' | 'lost' | 'problem'> | null,
): boolean {
    return (
        account !== null &&
        (account.waiting.length > 0 || account.lost.length > 0 || account.problem !== null)
    );
}
