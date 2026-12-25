import { BrainIcon, ClockIcon, MonitorIcon, ShapesIcon, SlidersHorizontalIcon } from 'lucide-react';
import type { LucideIcon } from 'lucide-react';
import type { ComponentType } from 'react';

import ArtifactsPanel from '@/panels/ArtifactsPanel';
import ComputerPanel from '@/panels/ComputerPanel';
import MemoryPanel from '@/panels/MemoryPanel';
import ProfilePanel from '@/panels/ProfilePanel';
import RoutinesPanel from '@/panels/RoutinesPanel';
import type { Nano } from '@/lib/types';

export interface Panel {
    id: string;
    label: string;
    icon: LucideIcon;
    Content: ComponentType<{ nano: Nano }>;
}

/** What can open beside a chat. A slice adds its panel here and gets a button in the chat's bar. */
export const PANELS: Panel[] = [
    { id: 'computer', label: 'Computer', icon: MonitorIcon, Content: ComputerPanel },
    { id: 'artifacts', label: 'Artifacts', icon: ShapesIcon, Content: ArtifactsPanel },
    { id: 'memory', label: 'Memory', icon: BrainIcon, Content: MemoryPanel },
    { id: 'routines', label: 'Routines', icon: ClockIcon, Content: RoutinesPanel },
    { id: 'profile', label: 'Profile', icon: SlidersHorizontalIcon, Content: ProfilePanel },
];
