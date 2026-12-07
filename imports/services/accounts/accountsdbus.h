// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

#pragma once

#include <QDBusConnection>
#include <QDBusMessage>
#include <QString>
#include <QVariantList>

#include <functional>

// Asynchronous calls to AccountsService. Nothing here blocks, so a slow or
// missing daemon never stalls the user interface.
namespace AccountsDBus {

extern const QString service;
extern const QString managerPath;
extern const QString managerInterface;
extern const QString userInterface;
extern const QString propertiesInterface;

// The handler receives the reply or the error message, unless context is
// destroyed first. Calls wait for the user to answer a polkit prompt.
void call(const QDBusConnection &bus, const QString &path, const QString &interface,
          const QString &method, const QVariantList &arguments, QObject *context,
          std::function<void(const QDBusMessage &)> handler);

} // namespace AccountsDBus
