import type { ReactNode } from 'react';

interface Props {
    /** So something else on the page can point to it. */
    id?: string;
    label: string;
    title: ReactNode;
    /** The buttons or links under it. */
    actions?: ReactNode;
    /** What to know before pressing one. */
    children?: ReactNode;
}

/** Something in a chat that waits for someone, or that they can open. */
export default function ChatCard({ id, label, title, actions, children }: Props) {
    return (
        <section
            id={id}
            tabIndex={id ? -1 : undefined}
            aria-label={label}
            data-from="card"
            className="chat-card"
        >
            <p className="font-medium wrap-anywhere">{title}</p>
            {children && (
                <div className="mt-0.5 space-y-0.5 text-body-sm wrap-anywhere text-muted-foreground empty:hidden">
                    {children}
                </div>
            )}
            {actions && <div className="mt-3 flex flex-wrap gap-2">{actions}</div>}
        </section>
    );
}
