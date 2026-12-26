use leptos::prelude::*;
use untamo_core::models::DeviceType;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Close,
    Pencil,
    Trash,
    Plus,
    Minus,
    QrCode,
    ChevronDown,
    ChevronUp,
    Play,
    Square,
    RefreshCw,
    CheckCircle,
    Ban,
    AlertTriangle,
    Smartphone,
    Tablet,
    Monitor,
    Globe,
    Cpu,
    LayoutGrid,
    #[cfg(feature = "admin")]
    Users,
    #[cfg(feature = "admin")]
    Server,
    Clock,
    Timer,
    Smile,
    Github,
    Flag,
    RotateCcw,
    Pause,
    Save,
    FileText,
    FileSpreadsheet,
    FolderOpen,
}

#[component]
pub fn LucideIcon(icon: Icon, #[prop(optional, default = 16)] size: u32) -> impl IntoView {
    let size = size.to_string();
    match icon {
        Icon::Close => view! {
            <svg xmlns="http://www.w3.org/2000/svg" width=size.clone() height=size.clone() viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <path d="M18 6 6 18" />
                <path d="m6 6 12 12" />
            </svg>
        }
        .into_any(),
        Icon::Pencil => view! {
            <svg xmlns="http://www.w3.org/2000/svg" width=size.clone() height=size.clone() viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <path d="M21.174 6.812a1 1 0 0 0-3.986-3.987L3.842 16.174a2 2 0 0 0-.5.83l-1.321 4.352a.5.5 0 0 0 .623.622l4.353-1.32a2 2 0 0 0 .83-.497z" />
                <path d="m15 5 4 4" />
            </svg>
        }
        .into_any(),
        Icon::Trash => view! {
            <svg xmlns="http://www.w3.org/2000/svg" width=size.clone() height=size.clone() viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <path d="M10 11v6" />
                <path d="M14 11v6" />
                <path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6" />
                <path d="M3 6h18" />
                <path d="M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2" />
            </svg>
        }
        .into_any(),
        Icon::Plus => view! {
            <svg xmlns="http://www.w3.org/2000/svg" width=size.clone() height=size.clone() viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <path d="M5 12h14" />
                <path d="M12 5v14" />
            </svg>
        }
        .into_any(),
        Icon::Minus => view! {
            <svg xmlns="http://www.w3.org/2000/svg" width=size.clone() height=size.clone() viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <path d="M5 12h14" />
            </svg>
        }
        .into_any(),
        Icon::QrCode => view! {
            <svg xmlns="http://www.w3.org/2000/svg" width=size.clone() height=size.clone() viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <rect width="5" height="5" x="3" y="3" rx="1" />
                <rect width="5" height="5" x="16" y="3" rx="1" />
                <rect width="5" height="5" x="3" y="16" rx="1" />
                <path d="M21 16h-3a2 2 0 0 0-2 2v3" />
                <path d="M21 21v.01" />
                <path d="M12 7v3a2 2 0 0 1-2 2H7" />
                <path d="M3 12h.01" />
                <path d="M12 3h.01" />
                <path d="M12 16v.01" />
                <path d="M16 12h1" />
                <path d="M21 12v.01" />
                <path d="M12 21v-1" />
            </svg>
        }
        .into_any(),
        Icon::ChevronDown => view! {
            <svg xmlns="http://www.w3.org/2000/svg" width=size.clone() height=size.clone() viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <path d="m6 9 6 6 6-6" />
            </svg>
        }
        .into_any(),
        Icon::ChevronUp => view! {
            <svg xmlns="http://www.w3.org/2000/svg" width=size.clone() height=size.clone() viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <path d="m18 15-6-6-6 6" />
            </svg>
        }
        .into_any(),
        Icon::Play => view! {
            <svg xmlns="http://www.w3.org/2000/svg" width=size.clone() height=size.clone() viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <path d="M5 5a2 2 0 0 1 3.008-1.728l11.997 6.998a2 2 0 0 1 .003 3.458l-12 7A2 2 0 0 1 5 19z" />
            </svg>
        }
        .into_any(),
        Icon::Square => view! {
            <svg xmlns="http://www.w3.org/2000/svg" width=size.clone() height=size.clone() viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <rect width="18" height="18" x="3" y="3" rx="2" />
            </svg>
        }
        .into_any(),
        Icon::RefreshCw => view! {
            <svg xmlns="http://www.w3.org/2000/svg" width=size.clone() height=size.clone() viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8" />
                <path d="M21 3v5h-5" />
                <path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16" />
                <path d="M8 16H3v5" />
            </svg>
        }
        .into_any(),
        Icon::CheckCircle => view! {
            <svg xmlns="http://www.w3.org/2000/svg" width=size.clone() height=size.clone() viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <path d="M21.801 10A10 10 0 1 1 17 3.335" />
                <path d="m9 11 3 3L22 4" />
            </svg>
        }
        .into_any(),
        Icon::Ban => view! {
            <svg xmlns="http://www.w3.org/2000/svg" width=size.clone() height=size.clone() viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <circle cx="12" cy="12" r="10" />
                <path d="M4.929 4.929 19.07 19.071" />
            </svg>
        }
        .into_any(),
        Icon::AlertTriangle => view! {
            <svg xmlns="http://www.w3.org/2000/svg" width=size.clone() height=size.clone() viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3" />
                <path d="M12 9v4" />
                <path d="M12 17h.01" />
            </svg>
        }
        .into_any(),
        Icon::Smartphone => view! {
            <svg xmlns="http://www.w3.org/2000/svg" width=size.clone() height=size.clone() viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <rect width="14" height="20" x="5" y="2" rx="2" ry="2" />
                <path d="M12 18h.01" />
            </svg>
        }
        .into_any(),
        Icon::Tablet => view! {
            <svg xmlns="http://www.w3.org/2000/svg" width=size.clone() height=size.clone() viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <rect width="16" height="20" x="4" y="2" rx="2" ry="2" />
                <line x1="12" x2="12.01" y1="18" y2="18" />
            </svg>
        }
        .into_any(),
        Icon::Monitor => view! {
            <svg xmlns="http://www.w3.org/2000/svg" width=size.clone() height=size.clone() viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <rect width="20" height="14" x="2" y="3" rx="2" />
                <line x1="8" x2="16" y1="21" y2="21" />
                <line x1="12" x2="12" y1="17" y2="21" />
            </svg>
        }
        .into_any(),
        Icon::Globe => view! {
            <svg xmlns="http://www.w3.org/2000/svg" width=size.clone() height=size.clone() viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <circle cx="12" cy="12" r="10" />
                <path d="M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20" />
                <path d="M2 12h20" />
            </svg>
        }
        .into_any(),
        Icon::Cpu => view! {
            <svg xmlns="http://www.w3.org/2000/svg" width=size.clone() height=size.clone() viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <path d="M12 20v2" />
                <path d="M12 2v2" />
                <path d="M17 20v2" />
                <path d="M17 2v2" />
                <path d="M2 12h2" />
                <path d="M2 17h2" />
                <path d="M2 7h2" />
                <path d="M20 12h2" />
                <path d="M20 17h2" />
                <path d="M20 7h2" />
                <path d="M7 20v2" />
                <path d="M7 2v2" />
                <rect x="4" y="4" width="16" height="16" rx="2" />
                <rect x="8" y="8" width="8" height="8" rx="1" />
            </svg>
        }
        .into_any(),
        Icon::LayoutGrid => view! {
            <svg xmlns="http://www.w3.org/2000/svg" width=size.clone() height=size.clone() viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <rect width="7" height="7" x="3" y="3" rx="1" />
                <rect width="7" height="7" x="14" y="3" rx="1" />
                <rect width="7" height="7" x="14" y="14" rx="1" />
                <rect width="7" height="7" x="3" y="14" rx="1" />
            </svg>
        }
        .into_any(),
        #[cfg(feature = "admin")]
        Icon::Users => view! {
            <svg xmlns="http://www.w3.org/2000/svg" width=size.clone() height=size.clone() viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <path d="M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2" />
                <circle cx="9" cy="7" r="4" />
                <path d="M22 21v-2a4 4 0 0 0-3-3.87" />
                <path d="M16 3.13a4 4 0 0 1 0 7.75" />
            </svg>
        }
        .into_any(),
        #[cfg(feature = "admin")]
        Icon::Server => view! {
            <svg xmlns="http://www.w3.org/2000/svg" width=size.clone() height=size.clone() viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <rect width="20" height="8" x="2" y="2" rx="2" ry="2" />
                <rect width="20" height="8" x="2" y="14" rx="2" ry="2" />
                <line x1="6" x2="6.01" y1="6" y2="6" />
                <line x1="6" x2="6.01" y1="18" y2="18" />
            </svg>
        }
        .into_any(),
        Icon::Clock => view! {
            <svg xmlns="http://www.w3.org/2000/svg" width=size.clone() height=size.clone() viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <circle cx="12" cy="12" r="10" />
                <path d="M12 6v6l4 2" />
            </svg>
        }
        .into_any(),
        Icon::Timer => view! {
            <svg xmlns="http://www.w3.org/2000/svg" width=size.clone() height=size.clone() viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <line x1="10" x2="14" y1="2" y2="2" />
                <line x1="12" x2="15" y1="14" y2="11" />
                <circle cx="12" cy="14" r="8" />
            </svg>
        }
        .into_any(),
        Icon::Smile => view! {
            <svg xmlns="http://www.w3.org/2000/svg" width=size.clone() height=size.clone() viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <circle cx="12" cy="12" r="10" />
                <path d="M8 14s1.5 2 4 2 4-2 4-2" />
                <line x1="9" x2="9.01" y1="9" y2="9" />
                <line x1="15" x2="15.01" y1="9" y2="9" />
            </svg>
        }
        .into_any(),
        Icon::Github => view! {
            <svg xmlns="http://www.w3.org/2000/svg" width=size.clone() height=size.clone() viewBox="0 0 24 24" fill="currentColor">
                <path d="M12 .297c-6.63 0-12 5.373-12 12 0 5.303 3.438 9.8 8.205 11.385.6.113.82-.258.82-.577 0-.285-.01-1.04-.015-2.04-3.338.724-4.042-1.61-4.042-1.61C4.422 18.07 3.633 17.7 3.633 17.7c-1.087-.744.084-.729.084-.729 1.205.084 1.838 1.236 1.838 1.236 1.07 1.835 2.809 1.305 3.495.998.108-.776.417-1.305.76-1.605-2.665-.3-5.466-1.332-5.466-5.93 0-1.31.465-2.38 1.235-3.22-.135-.303-.54-1.523.105-3.176 0 0 1.005-.322 3.3 1.23.96-.267 1.98-.399 3-.405 1.02.006 2.04.138 3 .405 2.28-1.552 3.285-1.23 3.285-1.23.645 1.653.24 2.873.12 3.176.765.84 1.23 1.91 1.23 3.22 0 4.61-2.805 5.625-5.475 5.92.42.36.81 1.096.81 2.22 0 1.606-.015 2.896-.015 3.286 0 .315.21.69.825.57C20.565 22.092 24 17.592 24 12.297c0-6.627-5.373-12-12-12" />
            </svg>
        }
        .into_any(),
        Icon::Flag => view! {
            <svg xmlns="http://www.w3.org/2000/svg" width=size.clone() height=size.clone() viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <path d="M4 22V4a1 1 0 0 1 .4-.8A6 6 0 0 1 8 2c3 0 5 2 7.333 2q2 0 3.067-.8A1 1 0 0 1 20 4v10a1 1 0 0 1-.4.8A6 6 0 0 1 16 16c-3 0-5-2-8-2a6 6 0 0 0-4 1.528" />
            </svg>
        }
        .into_any(),
        Icon::RotateCcw => view! {
            <svg xmlns="http://www.w3.org/2000/svg" width=size.clone() height=size.clone() viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8" />
                <path d="M3 3v5h5" />
            </svg>
        }
        .into_any(),
        Icon::Pause => view! {
            <svg xmlns="http://www.w3.org/2000/svg" width=size.clone() height=size.clone() viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <rect x="14" y="3" width="5" height="18" rx="1" />
                <rect x="5" y="3" width="5" height="18" rx="1" />
            </svg>
        }
        .into_any(),
        Icon::Save => view! {
            <svg xmlns="http://www.w3.org/2000/svg" width=size.clone() height=size.clone() viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <path d="M15.2 3a2 2 0 0 1 1.4.6l3.8 3.8a2 2 0 0 1 .6 1.4V19a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2z" />
                <path d="M17 21v-7a1 1 0 0 0-1-1H8a1 1 0 0 0-1 1v7" />
                <path d="M7 3v4a1 1 0 0 0 1 1h7" />
            </svg>
        }
        .into_any(),
        Icon::FileText => view! {
            <svg xmlns="http://www.w3.org/2000/svg" width=size.clone() height=size.clone() viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <path d="M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z" />
                <path d="M14 2v5a1 1 0 0 0 1 1h5" />
                <path d="M10 9H8" />
                <path d="M16 13H8" />
                <path d="M16 17H8" />
            </svg>
        }
        .into_any(),
        Icon::FileSpreadsheet => view! {
            <svg xmlns="http://www.w3.org/2000/svg" width=size.clone() height=size.clone() viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <path d="M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z" />
                <path d="M14 2v5a1 1 0 0 0 1 1h5" />
                <path d="M8 13h2" />
                <path d="M14 13h2" />
                <path d="M8 17h2" />
                <path d="M14 17h2" />
            </svg>
        }
        .into_any(),
        Icon::FolderOpen => view! {
            <svg xmlns="http://www.w3.org/2000/svg" width=size.clone() height=size.clone() viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <path d="m6 14 1.5-2.9A2 2 0 0 1 9.24 10H20a2 2 0 0 1 1.94 2.5l-1.54 6a2 2 0 0 1-1.95 1.5H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H18a2 2 0 0 1 2 2v2" />
            </svg>
        }
        .into_any(),
    }
}

#[component]
pub fn DeviceIcon(device: DeviceType, #[prop(optional, default = 16)] size: u32) -> impl IntoView {
    let icon = match device {
        DeviceType::Browser => Icon::Globe,
        DeviceType::IoT => Icon::Cpu,
        DeviceType::Phone => Icon::Smartphone,
        DeviceType::Tablet => Icon::Tablet,
        DeviceType::Desktop => Icon::Monitor,
        DeviceType::Other => Icon::LayoutGrid,
    };
    view! { <LucideIcon icon=icon size=size /> }
}
