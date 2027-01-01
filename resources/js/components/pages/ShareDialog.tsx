import { router, usePage } from '@inertiajs/react';
import { GlobeIcon, LockIcon, UsersIcon } from 'lucide-react';
import { useId, useState } from 'react';

import CopyButton from '@/components/chat/CopyButton';
import Guests from '@/components/pages/Guests';
import OtherNanos from '@/components/pages/OtherNanos';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Switch } from '@/components/ui/switch';
import { KINDS } from '@/lib/artifacts';
import type { OwnPage, PageLink } from '@/lib/pages';
import { inBackground, orSay } from '@/lib/saves';

interface Props {
    page: OwnPage;
    /** The version on screen, which is the one that gets shared. */
    shown: number;
    nanoName: string;
    hasLists: boolean;
    /** Whether it can save something. */
    remembers: boolean;
}

interface ButtonProps {
    page: OwnPage;
    className?: string;
    onClick: () => void;
}

/** Opens the window below. Its icon says whether only the space can see it. */
export function ShareButton({ page, className, onClick }: ButtonProps) {
    return (
        <Button variant="secondary" className={className} onClick={onClick}>
            {page.link ? <GlobeIcon /> : page.has_guests ? <UsersIcon /> : <LockIcon />}
            Share
        </Button>
    );
}

interface DialogProps extends Props {
    open: boolean;
    onOpenChange: (open: boolean) => void;
}

/** Who can see it, and all that changes that. Only people in its space get here, and nanos have no way to do any of it. */
export function ShareDialog({ open, onOpenChange, ...props }: DialogProps) {
    const { page, nanoName, hasLists, remembers } = props;

    return (
        <Dialog open={open} onOpenChange={onOpenChange}>
            <DialogContent>
                <DialogHeader>
                    <DialogTitle>{titleOf(page)}</DialogTitle>
                    <DialogDescription>
                        <WhoSees page={page} />
                    </DialogDescription>
                </DialogHeader>
                {page.from_outside && (
                    <Guests
                        page={page.id}
                        nanoName={nanoName}
                        isApp={page.kind === 'html'}
                        shared={page.from_outside}
                    />
                )}
                <section className="space-y-4 border-t pt-4">
                    <ShareSettings {...props} />
                </section>
                {page.nanos && page.nanos.length > 0 && (
                    <OtherNanos page={page.id} nanoName={nanoName} nanos={page.nanos} />
                )}
                {hasLists && (
                    <p className="text-body-sm text-muted-foreground">
                        The lists on it, and everything counted from them, only ever show up for
                        people in this space.
                    </p>
                )}
                {remembers && page.link && (
                    <p className="text-body-sm text-muted-foreground">
                        What it saves in here never shows up with the public link, and nobody can
                        save anything there.
                    </p>
                )}
            </DialogContent>
        </Dialog>
    );
}

function titleOf({ kind }: OwnPage): string {
    return `Share this ${kind === 'html' ? 'artifact' : KINDS[kind].toLowerCase()}`;
}

function WhoSees({ page }: { page: OwnPage }) {
    const { isShared } = usePage<{ isShared: boolean }>().props;

    if (page.link) {
        return 'Anyone with the public link can read it, without signing in.';
    }

    if (page.has_guests) {
        return `${isShared ? 'People in this space' : 'You'} and your guests can see it.`;
    }

    return `Only ${isShared ? 'people in this space' : 'you'} can see it now.`;
}

function ShareSettings({ page, shown, nanoName }: Props) {
    const id = useId();
    const [error, setError] = useState<string>();
    const [saving, setSaving] = useState(false);
    const url = `/pages/${page.id}/link`;
    const options = {
        ...inBackground,
        ...orSay(setError),
        onStart: () => {
            setError(undefined);
            setSaving(true);
        },
        onFinish: () => setSaving(false),
    };
    const share = (revision: number, follows: boolean) =>
        router.put(url, { revision, follows }, options);

    return (
        <>
            <div className="flex items-center justify-between gap-4">
                <Label htmlFor={id}>Public link</Label>
                <Switch
                    id={id}
                    checked={page.link !== null}
                    disabled={saving}
                    onCheckedChange={(on) =>
                        on ? share(shown, false) : router.delete(url, options)
                    }
                />
            </div>
            {page.link && (
                <LinkSettings
                    link={page.link}
                    shown={shown}
                    newest={page.revision}
                    nanoName={nanoName}
                    saving={saving}
                    onShare={share}
                />
            )}
            <Problem text={error} />
        </>
    );
}

interface LinkSettingsProps {
    link: PageLink;
    shown: number;
    newest: number;
    nanoName: string;
    saving: boolean;
    onShare: (revision: number, follows: boolean) => void;
}

function LinkSettings({ link, shown, newest, nanoName, saving, onShare }: LinkSettingsProps) {
    const id = useId();
    const address = window.location.origin + link.path;
    const follows = link.revision === null;

    return (
        <>
            <div className="flex items-center gap-1">
                <Input
                    readOnly
                    aria-label="Link"
                    value={address}
                    className="min-w-0 flex-1 text-body-sm"
                    onFocus={(event) => event.target.select()}
                />
                <CopyButton label="Copy link" read={() => address} />
            </div>
            <div className="space-y-1">
                <div className="flex items-center justify-between gap-4">
                    <Label htmlFor={id}>Keep it up to date</Label>
                    <Switch
                        id={id}
                        checked={follows}
                        disabled={saving}
                        onCheckedChange={(on) => onShare(on ? newest : shown, on)}
                    />
                </div>
                <p className="text-body-sm text-muted-foreground">
                    {follows
                        ? `Whatever ${nanoName} changes shows up for everyone at once, before you’ve seen it.`
                        : `The link shows version ${link.revision}. Later changes stay private until you share them.`}
                </p>
            </div>
            {!follows && link.revision !== shown && (
                <Button variant="secondary" disabled={saving} onClick={() => onShare(shown, false)}>
                    Share version {shown} instead
                </Button>
            )}
            <p className="text-body-sm text-muted-foreground">
                The link keeps working while {nanoName} is archived. Turning it off stops it at
                once, and turning it on again makes a new one.
            </p>
        </>
    );
}
