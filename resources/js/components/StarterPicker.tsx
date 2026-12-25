import Face from '@/components/Face';
import { STARTERS } from '@/lib/starters';
import type { Profile } from '@/lib/starters';

interface Props {
    legend: string;
    chosen: Profile;
    onPick: (starter: Profile) => void;
}

/** The starting points for a new nano, to pick one. */
export default function StarterPicker({ legend, chosen, onPick }: Props) {
    return (
        <fieldset>
            <legend className="mb-2 text-body text-muted-foreground">{legend}</legend>
            <div className="grid grid-cols-3 gap-2 sm:grid-cols-6">
                {STARTERS.map((option) => (
                    <label
                        key={option.role}
                        className="relative flex cursor-pointer flex-col items-center gap-2 rounded-xl border px-1 py-3 text-center text-body-sm hover:bg-accent has-checked:border-ring has-focus-visible:ring-3 has-focus-visible:ring-ring/50"
                    >
                        <input
                            type="radio"
                            name="starter"
                            className="sr-only"
                            checked={option === chosen}
                            onChange={() => onPick(option)}
                        />
                        <Face nano={option} className="size-11" />
                        {option.role || 'Blank'}
                    </label>
                ))}
            </div>
        </fieldset>
    );
}
