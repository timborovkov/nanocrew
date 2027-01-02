import { cn } from '@/lib/utils';

/** The icon an artifact has on a home screen. The server draws it, so it's the same everywhere. */
export default function AppIcon({ icon, className }: { icon: string; className?: string }) {
    return (
        <img
            src={`${icon}/180`}
            alt=""
            draggable={false}
            className={cn('shrink-0 rounded-[28%]', className)}
        />
    );
}
