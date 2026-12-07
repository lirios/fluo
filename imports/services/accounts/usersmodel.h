// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

#pragma once

#include "useraccount.h"

#include <QAbstractListModel>
#include <QList>
#include <QtQmlIntegration>

// The accounts listed by AccountsService, exposed through the "user" role
class UsersModel : public QAbstractListModel
{
    Q_OBJECT
    QML_ELEMENT
    QML_UNCREATABLE("Use Accounts.users")

    Q_PROPERTY(int count READ count NOTIFY countChanged FINAL)

public:
    enum Role { UserRole = Qt::UserRole + 1 };

    using QAbstractListModel::QAbstractListModel;

    int count() const;
    int rowCount(const QModelIndex &parent = QModelIndex()) const override;
    QVariant data(const QModelIndex &index, int role) const override;
    QHash<int, QByteArray> roleNames() const override;

    Q_INVOKABLE UserAccount *get(int row) const;

    void add(UserAccount *user);
    void remove(UserAccount *user);
    QList<UserAccount *> users() const;

Q_SIGNALS:
    void countChanged();

private:
    QList<UserAccount *> m_users;
};
