import ConfirmButton from '@/components/ConfirmButton';
import SwitchButton from '@/components/places/SwitchButton';
import { Button } from '@/components/ui/button';
import { countComputers, hasKey, whose } from '@/lib/places';
import type { PlaceCard } from '@/lib/types';

export type Task = 'switch' | 'test' | 'clear' | 'disconnect';

interface Props {
    card: PlaceCard;
    /** Where nanos have their computers now. */
    current: PlaceCard;
    /** What's being done here now. */
    busy: Task | null;
    onStart: (task: Task) => void;
    onEdit: () => void;
}

/** The buttons of a place. */
export default function PlaceActions({ card, current, busy, onStart, onEdit }: Props) {
    const usable = hasKey(card);
    const disabled = busy !== null;

    return (
        <div className="flex flex-wrap gap-2">
            {!card.chosen && usable && !card.problem && (
                <SwitchButton
                    from={current}
                    to={card}
                    disabled={disabled}
                    onConfirm={() => onStart('switch')}
                />
            )}
            {usable && (
                <Button
                    variant="outline"
                    size="sm"
                    disabled={disabled}
                    onClick={() => onStart('test')}
                >
                    {busy === 'test' ? 'Testing' : 'Test connection'}
                </Button>
            )}
            {card.needs_key && (
                <Button variant="outline" size="sm" disabled={disabled} onClick={onEdit}>
                    {usable ? 'Replace key' : 'Connect'}
                </Button>
            )}
            {!card.chosen && (
                <Cleanup card={card} usable={usable} disabled={disabled} onStart={onStart} />
            )}
        </div>
    );
}

interface CleanupProps extends Pick<Props, 'card' | 'onStart'> {
    usable: boolean;
    disabled: boolean;
}

/** What's left to do with a place nanos don't use. */
function Cleanup({ card, usable, disabled, onStart }: CleanupProps) {
    const count = countComputers(card.computers);
    const left = card.computers > 0;

    return (
        <>
            {left && usable && (
                <ConfirmButton
                    label="Remove old computers"
                    title={`Remove ${count}?`}
                    action="Remove"
                    size="sm"
                    disabled={disabled}
                    onConfirm={() => onStart('clear')}
                >
                    This deletes their files for good.{whose(card)} Nanos keep the computers they
                    have now.
                </ConfirmButton>
            )}
            {card.key.from === 'settings' && (
                <ConfirmButton
                    label="Disconnect"
                    title={`Disconnect ${card.name}?`}
                    action="Disconnect"
                    size="sm"
                    disabled={disabled}
                    onConfirm={() => onStart('disconnect')}
                >
                    This deletes the saved key.{' '}
                    {card.key.also_server
                        ? 'Nanocrew goes back to the one in the server’s configuration, and nothing else changes.'
                        : left && forgetting(card)}
                </ConfirmButton>
            )}
            {left && !usable && (
                <ConfirmButton
                    label="Forget old computers"
                    title={`Forget ${count}?`}
                    action="Forget"
                    size="sm"
                    disabled={disabled}
                    onConfirm={() => onStart('disconnect')}
                >
                    {forgetting(card)}
                </ConfirmButton>
            )}
        </>
    );
}

function forgetting(card: PlaceCard): string {
    return `Nanocrew forgets ${countComputers(card.computers)} there without removing them, and they may go on costing money.${whose(card)} Delete them at ${card.name} yourself.`;
}
