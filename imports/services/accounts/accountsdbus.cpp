// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

#include "accountsdbus.h"

#include <QDBusPendingCallWatcher>

#include <limits>

using namespace Qt::StringLiterals;

const QString AccountsDBus::service = u"org.freedesktop.Accounts"_s;
const QString AccountsDBus::managerPath = u"/org/freedesktop/Accounts"_s;
const QString AccountsDBus::managerInterface = u"org.freedesktop.Accounts"_s;
const QString AccountsDBus::userInterface = u"org.freedesktop.Accounts.User"_s;
const QString AccountsDBus::propertiesInterface = u"org.freedesktop.DBus.Properties"_s;

void AccountsDBus::call(const QDBusConnection &bus, const QString &path, const QString &interface,
                        const QString &method, const QVariantList &arguments, QObject *context,
                        std::function<void(const QDBusMessage &)> handler)
{
    auto message = QDBusMessage::createMethodCall(service, path, interface, method);
    message.setArguments(arguments);
    message.setInteractiveAuthorizationAllowed(true);

    // INT_MAX means no timeout
    auto *watcher = new QDBusPendingCallWatcher(
        bus.asyncCall(message, std::numeric_limits<int>::max()), context);
    QObject::connect(watcher, &QDBusPendingCallWatcher::finished, context,
                     [handler = std::move(handler)](QDBusPendingCallWatcher *finished) {
                         finished->deleteLater();
                         handler(finished->reply());
                     });
}
