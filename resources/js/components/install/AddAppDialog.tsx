import AppIcon from '@/components/artifacts/AppIcon';
import InstallGuide from '@/components/install/InstallGuide';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { addLabel } from '@/lib/install';
import type { OwnApp } from '@/lib/install';

interface Props {
    app: OwnApp;
    icon: string;
    open: boolean;
    onOpenChange: (open: boolean) => void;
}

/** How to put an artifact on a home screen, or among the apps of a computer. */
export default function AddAppDialog({ app, icon, open, onOpenChange }: Props) {
    return (
        <Dialog open={open} onOpenChange={onOpenChange}>
            <DialogContent size="md">
                <DialogHeader>
                    <DialogTitle>{addLabel()}</DialogTitle>
                    <DialogDescription>
                        It gets this name and icon, and opens without Nanocrew around it.
                    </DialogDescription>
                </DialogHeader>
                <div className="flex items-center gap-3">
                    <AppIcon icon={icon} className="size-12" />
                    <p className="min-w-0 text-body font-medium wrap-anywhere">{app.name}</p>
                </div>
                <InstallGuide isMain app={app} />
            </DialogContent>
        </Dialog>
    );
}
