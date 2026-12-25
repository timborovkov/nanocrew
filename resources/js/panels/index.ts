import { BrainIcon, ClockIcon, MonitorIcon, ShapesIcon, SlidersHorizontalIcon } from 'lucide-react';
import type { LucideIcon } from 'lucide-react';
import type { ComponentType } from 'react';

import ArtifactsPanel from '@/panels/ArtifactsPanel';
import ComputerPanel from '@/panels/ComputerPanel';
import MemoryPanel from '@/panels/MemoryPanel';
import ProfilePanel from '@/panels/ProfilePanel';
import RoutinesPanel from '@/panels/RoutinesPanel';
import type { PANEL_IDS } from '@/lib/commands';
import type { Nano } from '@/lib/types';

export interface Panel {
    /** Also the name of its command. */
    id: (typeof PANEL_IDS)[number];
    label: string;
    /** What's in it, for its command. */
    about: string;
    icon: LucideIcon;
    Content: ComponentType<{ nano: Nano }>;
}

/** What can open beside a chat. A slice adds its panel here and gets a button in the chat's bar. */
export const PANELS: Panel[] = [
    {
        id: 'computer',
        label: 'Computer',
        about: 'See its files, browser and screen',
        icon: MonitorIcon,
        Content: ComputerPanel,
    },
    {
        id: 'artifacts',
        label: 'Artifacts',
        about: 'Open what it made for you',
        icon: ShapesIcon,
        Content: ArtifactsPanel,
    },
    {
        id: 'memory',
        label: 'Memory',
        about: 'See and change what it remembers',
        icon: BrainIcon,
        Content: MemoryPanel,
    },
    {
        id: 'routines',
        label: 'Routines',
        about: 'See and plan what it does by itself',
        icon: ClockIcon,
        Content: RoutinesPanel,
    },
    {
        id: 'profile',
        label: 'Profile',
        about: 'Change its name, instructions, approvals and model',
        icon: SlidersHorizontalIcon,
        Content: ProfilePanel,
    },
];
