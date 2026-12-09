// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

#pragma once

// The actions systemd-logind can perform and report on
enum class PowerAction {
    PowerOff,
    Reboot,
    Suspend,
    Hibernate,
    HybridSleep,
};

inline constexpr int PowerActionCount = 5;
