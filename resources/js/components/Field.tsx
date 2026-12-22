import { useId } from 'react';
import type { ReactNode } from 'react';

export const inputClass =
    'w-full rounded-md border border-line bg-white px-3 py-2 text-base text-ink outline-none focus-visible:border-rust focus-visible:ring-2 focus-visible:ring-rust/25';
export const buttonClass =
    'rounded-md bg-ink px-4 py-2 font-medium text-white outline-none hover:bg-rust focus-visible:ring-2 focus-visible:ring-rust focus-visible:ring-offset-2 disabled:opacity-50';
export const quietButtonClass =
    'rounded-md border border-line bg-white px-4 py-2 font-medium text-ink outline-none hover:border-ink focus-visible:ring-2 focus-visible:ring-rust focus-visible:ring-offset-2 disabled:opacity-50';

interface Props {
    label: string;
    hint?: string;
    error?: string;
    children: (id: string) => ReactNode;
}

export default function Field({ label, hint, error, children }: Props) {
    const id = useId();

    return (
        <div className="space-y-1.5">
            <label htmlFor={id} className="block font-medium">
                {label}
            </label>
            {children(id)}
            {hint && <p className="text-sm text-muted">{hint}</p>}
            {error && <p className="text-sm text-rust">{error}</p>}
        </div>
    );
}
