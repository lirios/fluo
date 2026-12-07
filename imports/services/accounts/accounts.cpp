// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

#include "accounts.h"
#include "accountsdbus.h"

#include <QDBusArgument>
#include <QDBusServiceWatcher>
#include <QLoggingCategory>

#include <unistd.h>

using namespace Qt::StringLiterals;

Q_STATIC_LOGGING_CATEGORY(lcAccounts, "fluo.services.accounts")

Accounts::Accounts(QObject *parent)
    : QObject(parent)
    , m_bus(QDBusConnection::systemBus())
    , m_users(new UsersModel(this))
{
    m_bus.connect(AccountsDBus::service, AccountsDBus::managerPath, AccountsDBus::managerInterface,
                  u"UserAdded"_s, this, SLOT(handleUserAdded(QDBusObjectPath)));
    m_bus.connect(AccountsDBus::service, AccountsDBus::managerPath, AccountsDBus::managerInterface,
                  u"UserDeleted"_s, this, SLOT(handleUserDeleted(QDBusObjectPath)));
    m_bus.connect(AccountsDBus::service, AccountsDBus::managerPath,
                  AccountsDBus::propertiesInterface, u"PropertiesChanged"_s, this,
                  SLOT(refreshProperties()));

    // Reload when the daemon is restarted
    auto *watcher = new QDBusServiceWatcher(AccountsDBus::service, m_bus,
                                            QDBusServiceWatcher::WatchForOwnerChange, this);
    connect(watcher, &QDBusServiceWatcher::serviceOwnerChanged, this,
            [this](const QString &, const QString &, const QString &newOwner) {
                if (newOwner.isEmpty())
                    setAvailable(false);
                else
                    load();
            });

    load();
}

bool Accounts::isAvailable() const
{
    return m_available;
}

QString Accounts::daemonVersion() const
{
    return m_daemonVersion;
}

bool Accounts::hasNoUsers() const
{
    return m_hasNoUsers;
}

bool Accounts::hasMultipleUsers() const
{
    return m_hasMultipleUsers;
}

UserAccount *Accounts::currentUser() const
{
    return m_currentUser;
}

UsersModel *Accounts::users() const
{
    return m_users;
}

QStringList Accounts::usersLanguages() const
{
    return m_usersLanguages;
}

void Accounts::loadUsersLanguages()
{
    invoke(u"GetUsersLanguages"_s, {}, [this](const QDBusMessage &reply) {
        const QStringList languages = reply.arguments().value(0).toStringList();
        if (std::exchange(m_usersLanguages, languages) != languages)
            Q_EMIT usersLanguagesChanged();
    });
}

void Accounts::findUserById(qint64 userId)
{
    invokeForUser(u"FindUserById"_s, {userId},
                  [this](UserAccount *user) { Q_EMIT userFound(user); });
}

void Accounts::findUserByName(const QString &userName)
{
    invokeForUser(u"FindUserByName"_s, {userName},
                  [this](UserAccount *user) { Q_EMIT userFound(user); });
}

void Accounts::createUser(const QString &userName, const QString &realName,
                          UserAccount::AccountType accountType)
{
    invokeForUser(u"CreateUser"_s, {userName, realName, static_cast<int>(accountType)},
                  [this](UserAccount *user) { Q_EMIT userCreated(user); });
}

void Accounts::deleteUser(qint64 userId, bool removeFiles)
{
    invoke(u"DeleteUser"_s, {userId, removeFiles});
}

void Accounts::cacheUser(const QString &userName)
{
    invoke(u"CacheUser"_s, {userName}, [this](const QDBusMessage &reply) {
        listUser(qdbus_cast<QDBusObjectPath>(reply.arguments().value(0)).path());
    });
}

void Accounts::uncacheUser(const QString &userName)
{
    // The daemon emits UserDeleted
    invoke(u"UncacheUser"_s, {userName});
}

void Accounts::handleUserAdded(const QDBusObjectPath &path)
{
    listUser(path.path());
}

void Accounts::handleUserDeleted(const QDBusObjectPath &path)
{
    m_listed.remove(path.path());

    UserAccount *user = m_accounts.value(path.path());
    if (!user)
        return;

    m_users->remove(user);

    // Also emitted by UncacheUser, and the current user still exists then
    if (user != m_currentUser) {
        m_accounts.remove(path.path());
        user->deleteLater();
    }
}

void Accounts::refreshProperties()
{
    AccountsDBus::call(
        m_bus, AccountsDBus::managerPath, AccountsDBus::propertiesInterface, u"GetAll"_s,
        {AccountsDBus::managerInterface}, this, [this](const QDBusMessage &reply) {
            if (reply.type() == QDBusMessage::ErrorMessage) {
                qCWarning(lcAccounts, "AccountsService is not available: %ls",
                          qUtf16Printable(reply.errorMessage()));
                setAvailable(false);
                Q_EMIT requestFailed(u"GetAll"_s, reply.errorName(), reply.errorMessage());
                return;
            }

            const auto properties = qdbus_cast<QVariantMap>(reply.arguments().value(0));

            const QString version = properties.value(u"DaemonVersion"_s).toString();
            if (std::exchange(m_daemonVersion, version) != version)
                Q_EMIT daemonVersionChanged();
            const bool noUsers = properties.value(u"HasNoUsers"_s).toBool();
            if (std::exchange(m_hasNoUsers, noUsers) != noUsers)
                Q_EMIT hasNoUsersChanged();
            const bool multipleUsers = properties.value(u"HasMultipleUsers"_s).toBool();
            if (std::exchange(m_hasMultipleUsers, multipleUsers) != multipleUsers)
                Q_EMIT hasMultipleUsersChanged();

            setAvailable(true);
        });
}

void Accounts::load()
{
    refreshProperties();

    for (UserAccount *user : std::as_const(m_accounts))
        user->refresh();

    invoke(u"ListCachedUsers"_s, {}, [this](const QDBusMessage &reply) {
        const auto paths = qdbus_cast<QList<QDBusObjectPath>>(reply.arguments().value(0));

        // Drop accounts removed while the daemon was away
        QSet<QString> current;
        for (const QDBusObjectPath &path : paths)
            current.insert(path.path());
        const QSet<QString> gone = m_listed - current;
        for (const QString &path : gone)
            handleUserDeleted(QDBusObjectPath(path));

        for (const QDBusObjectPath &path : paths)
            listUser(path.path());
    });

    invokeForUser(u"FindUserById"_s, {static_cast<qint64>(getuid())}, [this](UserAccount *user) {
        if (std::exchange(m_currentUser, user) != user)
            Q_EMIT currentUserChanged();
    });
}

void Accounts::invoke(const QString &method, const QVariantList &arguments, ReplyHandler handler)
{
    AccountsDBus::call(m_bus, AccountsDBus::managerPath, AccountsDBus::managerInterface, method,
                       arguments, this,
                       [this, method, handler = std::move(handler)](const QDBusMessage &reply) {
                           if (reply.type() == QDBusMessage::ErrorMessage)
                               Q_EMIT requestFailed(method, reply.errorName(),
                                                    reply.errorMessage());
                           else if (handler)
                               handler(reply);
                       });
}

void Accounts::invokeForUser(const QString &method, const QVariantList &arguments,
                             UserHandler handler)
{
    invoke(method, arguments, [this, handler = std::move(handler)](const QDBusMessage &reply) {
        UserAccount *user =
            ensureUser(qdbus_cast<QDBusObjectPath>(reply.arguments().value(0)).path());
        if (user->isLoaded()) {
            handler(user);
            return;
        }
        connect(
            user, &UserAccount::loadedChanged, this, [user, handler] { handler(user); },
            Qt::SingleShotConnection);
    });
}

UserAccount *Accounts::ensureUser(const QString &path)
{
    UserAccount *&user = m_accounts[path];
    if (user)
        return user;

    user = new UserAccount(m_bus, path, this);

    // Only add accounts to the model once their properties are known
    connect(user, &UserAccount::loadedChanged, this, [this, path, account = user] {
        if (m_listed.contains(path))
            m_users->add(account);
    });

    return user;
}

void Accounts::listUser(const QString &path)
{
    m_listed.insert(path);

    UserAccount *user = ensureUser(path);
    if (user->isLoaded())
        m_users->add(user);
}

void Accounts::setAvailable(bool available)
{
    if (std::exchange(m_available, available) != available)
        Q_EMIT availableChanged();
}
