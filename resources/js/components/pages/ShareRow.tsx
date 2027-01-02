import type { ReactNode } from 'react';

interface Props {
    /** A face, a letter or an icon, of 32 px. */
    sign: ReactNode;
    title: ReactNode;
    note?: ReactNode;
    /** What can be done with it, at its end. */
    actions?: ReactNode;
    /** What belongs to it and needs the whole width. */
    children?: ReactNode;
}

/** One line of who has an artifact: a guest, a link or a nano. */
export default function ShareRow({ sign, title, note, actions, children }: Props) {
    return (
        <li className="space-y-2">
            <div className="flex min-h-10 items-center gap-3">
                {sign}
                <div className="min-w-0 flex-1">
                    <p className="truncate text-body">{title}</p>
                    {note && (
                        <p className="text-body-sm break-words text-muted-foreground">{note}</p>
                    )}
                </div>
                {actions && <div className="-me-1.5 flex shrink-0 items-center">{actions}</div>}
            </div>
            {children}
        </li>
    );
}
