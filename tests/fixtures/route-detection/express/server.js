const express = require("express");

const app = express();
const router = express.Router();

app.get("/health", (req, res) => {
  res.send("ok");
});

router.post("/items", (req, res) => {
  res.status(201).end();
});

app.use("/api", router);
const orders = require("./orders");
router.use("/orders", orders);
app.use("/items", require("./items"));
const legacy = require("./legacy");
app.use("/legacy", legacy.router);
app.listen(3000);
