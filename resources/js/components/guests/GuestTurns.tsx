import PageText from '@/components/pages/PageText';
import { Spinner } from '@/components/ui/spinner';
import { stateOf } from '@/lib/guest-chat';
import type { GuestTurn } from '@/lib/guest-chat';
import { reveal } from '@/lib/reveal';

interface Props {
    turns: GuestTurn[];
    nano: string;
    /** Who has to allow what it asks for, as whoever reads this calls them. */
    reader: string;
    /** Who wrote these, if it's not whoever reads this. */
    writer?: string;
}

/** What a guest wrote to a nano and what it said, as both the guest and whoever pays for it read it. */
export default function GuestTurns({ turns, nano, reader, writer }: Props) {
    return (
        <ol className="space-y-5">
            {turns.map((turn) => {
                const state = turn.error ?? stateOf(turn, nano, reader);

                return (
                    <li key={turn.id} className="space-y-2">
                        <div className="ml-auto w-fit max-w-[85%] rounded-2xl bg-muted px-3.5 py-2">
                            <span className="sr-only">
                                {writer ? `${writer} wrote:` : 'You wrote:'}
                            </span>
                            <p dir="auto" className="text-body wrap-anywhere whitespace-pre-wrap">
                                {reveal(turn.text)}
                            </p>
                            {turn.from_artifact && (
                                <p className="text-label text-muted-foreground">
                                    Written by the artifact
                                </p>
                            )}
                        </div>
                        {turn.answers.length > 0 && (
                            <div className="text-body wrap-anywhere">
                                <span className="sr-only">{nano} answered:</span>
                                <PageText text={turn.answers.join('\n\n')} />
                            </div>
                        )}
                        {state && (
                            <p className="flex items-center gap-2 text-body-sm text-muted-foreground">
                                {turn.progress === 'working' && <Spinner />}
                                {state}
                            </p>
                        )}
                    </li>
                );
            })}
        </ol>
    );
}
