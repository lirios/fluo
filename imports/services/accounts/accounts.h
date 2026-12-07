// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

#pragma once

#include "useraccount.h"
#include "usersmodel.h"

#include <QDBusConnection>
#include <QDBusObjectPath>
#include <QHash>
#include <QObject>
#include <QSet>
#include <QStringList>
#include <QtQmlIntegration>

#include <functional>

// Frontend to the org.freedesktop.Accounts system service. Every method is
// asynchronous and reports errors with requestFailed().
class Accounts : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON

    // Whether the daemon is answering
    Q_PROPERTY(bool available READ isAvailable NOTIFY availableChanged FINAL)
    Q_PROPERTY(QString daemonVersion READ daemonVersion NOTIFY daemonVersionChanged FINAL)
    Q_PROPERTY(bool hasNoUsers READ hasNoUsers NOTIFY hasNoUsersChanged FINAL)
    Q_PROPERTY(bool hasMultipleUsers READ hasMultipleUsers NOTIFY hasMultipleUsersChanged FINAL)
    // The account running this process, null until loaded
    Q_PROPERTY(UserAccount *currentUser READ currentUser NOTIFY currentUserChanged FINAL)
    Q_PROPERTY(UsersModel *users READ users CONSTANT FINAL)
    // Languages of all users, most used first. Empty until
    // loadUsersLanguages() is called
    Q_PROPERTY(QStringList usersLanguages READ usersLanguages NOTIFY usersLanguagesChanged FINAL)

public:
    explicit Accounts(QObject *parent = nullptr);

    bool isAvailable() const;
    QString daemonVersion() const;
    bool hasNoUsers() const;
    bool hasMultipleUsers() const;
    UserAccount *currentUser() const;
    UsersModel *users() const;
    QStringList usersLanguages() const;

    Q_INVOKABLE void loadUsersLanguages();

    // Emit userFound()
    Q_INVOKABLE void findUserById(qint64 userId);
    Q_INVOKABLE void findUserByName(const QString &userName);

    // Emits userCreated()
    Q_INVOKABLE void createUser(const QString &userName, const QString &realName,
                                UserAccount::AccountType accountType = UserAccount::Standard);
    Q_INVOKABLE void deleteUser(qint64 userId, bool removeFiles);

    // Add an account to, or remove it from, the users model
    Q_INVOKABLE void cacheUser(const QString &userName);
    Q_INVOKABLE void uncacheUser(const QString &userName);

Q_SIGNALS:
    void availableChanged();
    void daemonVersionChanged();
    void hasNoUsersChanged();
    void hasMultipleUsersChanged();
    void currentUserChanged();
    void usersLanguagesChanged();
    void userFound(UserAccount *user);
    void userCreated(UserAccount *user);
    void requestFailed(const QString &method, const QString &errorName, const QString &errorMessage);

private Q_SLOTS:
    void handleUserAdded(const QDBusObjectPath &path);
    void handleUserDeleted(const QDBusObjectPath &path);
    void refreshProperties();

private:
    using ReplyHandler = std::function<void(const QDBusMessage &)>;
    using UserHandler = std::function<void(UserAccount *)>;

    void load();
    void invoke(const QString &method, const QVariantList &arguments, ReplyHandler handler = {});
    // Invokes a method returning a user path and waits for that user to load
    void invokeForUser(const QString &method, const QVariantList &arguments, UserHandler handler);
    UserAccount *ensureUser(const QString &path);
    void listUser(const QString &path);
    void setAvailable(bool available);

    QDBusConnection m_bus;
    UsersModel *m_users;
    QHash<QString, UserAccount *> m_accounts;
    QSet<QString> m_listed;
    UserAccount *m_currentUser = nullptr;
    QString m_daemonVersion;
    QStringList m_usersLanguages;
    bool m_available = false;
    bool m_hasNoUsers = false;
    bool m_hasMultipleUsers = false;
};
