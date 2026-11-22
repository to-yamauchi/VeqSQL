SELECT * FROM [Customers] ORDER BY [CustomerID];
SELECT * FROM [Products] ORDER BY [ProductID];
SELECT * FROM [OrderSummary] ORDER BY [OrderID];
SELECT o.[OrderID], c.[CustomerName], p.[ProductName], l.[Quantity], l.[UnitPrice], l.[Quantity] * l.[UnitPrice] AS [LineTotal] FROM (([Customers] c INNER JOIN [Orders] o ON c.[CustomerID] = o.[CustomerID]) INNER JOIN [OrderLines] l ON o.[OrderID] = l.[OrderID]) INNER JOIN [Products] p ON l.[ProductID] = p.[ProductID] ORDER BY o.[OrderID], l.[LineNo];
SELECT * FROM [TestValues] ORDER BY [ID];
