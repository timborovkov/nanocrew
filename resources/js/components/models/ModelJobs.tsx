import { Link, usePage } from '@inertiajs/react';
import {
    AudioLinesIcon,
    ChevronRightIcon,
    ImageIcon,
    MicIcon,
    SparklesIcon,
    Volume2Icon,
} from 'lucide-react';
import type { LucideIcon } from 'lucide-react';
import type { ComponentProps } from 'react';

import ModelPicker from '@/components/models/ModelPicker';
import PlanPictures from '@/components/models/PlanPictures';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogHeader,
    DialogTitle,
    DialogTrigger,
} from '@/components/ui/dialog';
import { modelJobs, whatPlanLeavesOut } from '@/lib/model-jobs';
import type { Job, JobKey } from '@/lib/model-jobs';
import type { Connection, PictureModel, SharedProps } from '@/lib/types';
import { cn } from '@/lib/utils';

interface Props {
    connections: Connection[];
    pictureModel: PictureModel | null;
    /** Whether models are picked right here. Otherwise each job leads to where that is. */
    picks?: boolean;
}

/** Where each job has all of its settings. */
const PLACES: Record<JobKey, string> = {
    thinking: '#main-model',
    pictures: '#picture-model',
    dictation: '/settings/voice#dictation',
    aloud: '/settings/voice#aloud',
    talking: '/settings/voice#talking',
};

const ICONS: Record<JobKey, LucideIcon> = {
    thinking: SparklesIcon,
    pictures: ImageIcon,
    dictation: MicIcon,
    aloud: Volume2Icon,
    talking: AudioLinesIcon,
};

const ROW =
    'flex min-h-14 w-full items-center gap-3 px-4 py-2.5 text-left outline-none transition-colors hover:bg-accent focus-visible:ring-3 focus-visible:ring-ring/50 focus-visible:ring-inset';

/** Everything a model can do for someone's nanos, and which one does it now. */
export default function ModelJobs({ connections, pictureModel, picks = false }: Props) {
    const { mainModel, voice } = usePage<SharedProps>().props;
    const jobs = modelJobs({ connections, pictureModel, mainModel, voice });
    const leftOut = whatPlanLeavesOut(jobs, connections);

    return (
        <>
            <ul className="divide-y overflow-hidden rounded-xl border">
                {jobs.map((job) => (
                    <li key={job.key}>
                        {picks && !job.has_no_model ? (
                            <JobDialog job={job} pictureModel={pictureModel} />
                        ) : (
                            <Place job={job} />
                        )}
                    </li>
                ))}
            </ul>
            {leftOut && <p className="mt-3 text-body-sm text-muted-foreground">{leftOut}</p>}
        </>
    );
}

/** What a row says: the job, who does it, and what's wrong with that, if anything. */
function Summary({ job }: { job: Job }) {
    const Icon = ICONS[job.key];

    return (
        <>
            <Icon aria-hidden className="size-5 shrink-0 text-muted-foreground" />
            <span className="min-w-0 flex-1">
                <span className="flex items-baseline justify-between gap-4">
                    <span className="shrink-0 text-body font-medium">{job.label}</span>
                    <span className="truncate text-body text-muted-foreground">{job.by}</span>
                </span>
                {job.problem && (
                    <span
                        className={cn(
                            'block text-body-sm',
                            job.is_broken ? 'text-destructive' : 'text-warning',
                        )}
                    >
                        {job.problem}
                    </span>
                )}
            </span>
            <ChevronRightIcon aria-hidden className="size-4 shrink-0 text-muted-foreground" />
        </>
    );
}

function Place({ job }: { job: Job }) {
    const place = PLACES[job.key];

    return place.startsWith('#') ? (
        <a href={place} className={ROW}>
            <Summary job={job} />
        </a>
    ) : (
        <Link href={place} className={ROW}>
            <Summary job={job} />
        </Link>
    );
}

interface JobProps {
    job: Job;
    pictureModel: PictureModel | null;
}

/** A row that opens what there is to know and pick about its job. */
function JobDialog({ job, pictureModel }: JobProps) {
    return (
        <Dialog>
            <DialogTrigger className={ROW}>
                <Summary job={job} />
            </DialogTrigger>
            <DialogContent>
                <DialogHeader>
                    <DialogTitle>{job.label}</DialogTitle>
                    <DialogDescription>{job.about}</DialogDescription>
                </DialogHeader>
                {job.key === 'pictures' && <PlanPictures model={pictureModel} />}
                <JobPicker job={job} pictureModel={pictureModel} />
                {job.terms && <p className="text-body-sm text-muted-foreground">{job.terms}</p>}
            </DialogContent>
        </Dialog>
    );
}

function JobPicker({ job, pictureModel }: JobProps) {
    const { mainModel, voice } = usePage<SharedProps>().props;
    const pickers: Record<JobKey, ComponentProps<typeof ModelPicker>> = {
        thinking: {
            label: 'Model',
            url: '/settings/main-model',
            connectionId: mainModel?.connection_id ?? null,
            model: mainModel?.connection_id ? mainModel.name : null,
            fallback: mainModel?.server ? `This server’s default (${mainModel.server})` : 'None',
        },
        pictures: {
            label: 'Model',
            url: '/settings/picture-model',
            groups: 'pictureGroups',
            connectionId: pictureModel?.connection_id ?? null,
            model: pictureModel?.name ?? null,
            fallback: 'None',
        },
        dictation: {
            label: 'Model',
            url: '/settings/voice/model',
            groups: 'listenerGroups',
            ...pickedOf(voice?.listener, voice?.gone),
            fallback: voice?.listens === 'server' ? 'This server' : 'Automatic',
        },
        aloud: {
            label: 'Model',
            url: '/settings/voice/speaker',
            groups: 'speakerGroups',
            ...pickedOf(voice?.aloud.speaker, voice?.aloud.gone),
            fallback: 'Automatic',
        },
        talking: {
            label: 'Real-time model',
            url: '/settings/voice/live',
            groups: 'liveGroups',
            connectionId: voice?.live.model?.connection_id ?? null,
            model: voice?.live.model?.model ?? voice?.live.gone ?? null,
            fallback: 'None: use the two above',
        },
    };

    return <ModelPicker {...pickers[job.key]} />;
}

type Picked = NonNullable<SharedProps['voice']>['listener'];

function pickedOf(model: Picked | undefined, gone: string | null | undefined) {
    // This server itself is none of the models there are to pick from...
    if (model?.provider === null) {
        return { connectionId: null, model: null };
    }

    return {
        connectionId: model?.picked ? model.connection_id : null,
        model: model?.picked ? model.model : (gone ?? null),
    };
}
