// SPDX-License-Identifier: MIT
pragma solidity ^0.8.20;

import "@openzeppelin/contracts/token/ERC20/IERC20.sol";
import "@openzeppelin/contracts/access/Ownable.sol";
import "@openzeppelin/contracts/utils/ReentrancyGuard.sol";

interface IUniswapV2Router {
    function swapExactTokensForTokens(
        uint256 amountIn,
        uint256 amountOutMin,
        address[] calldata path,
        address to,
        uint256 deadline
    ) external returns (uint256[] memory amounts);

    function getAmountsOut(uint256 amountIn, address[] calldata path)
        external
        view
        returns (uint256[] memory amounts);
}

/**
 * @title ArbitrageExecutor
 * @notice Executes atomic arbitrage trades across multiple DEXes
 * @dev Supports two-leg and triangular arbitrage, modular for flashloan integration
 */
contract ArbitrageExecutor is Ownable, ReentrancyGuard {
    // Events
    event ArbitrageExecuted(
        address indexed tokenIn,
        address indexed tokenOut,
        uint256 amountIn,
        uint256 profit,
        uint256 timestamp
    );

    event ProfitWithdrawn(address indexed token, uint256 amount, address indexed recipient);
    event EmergencyWithdraw(address indexed token, uint256 amount);

    // State variables
    address public profitRecipient;
    mapping(address => bool) public approvedRouters;
    mapping(address => bool) public approvedTokens;

    // Constants
    uint256 private constant MAX_INT = type(uint256).max;

    constructor(address _profitRecipient) Ownable(msg.sender) {
        require(_profitRecipient != address(0), "Invalid profit recipient");
        profitRecipient = _profitRecipient;
    }

    /**
     * @notice Execute two-leg arbitrage: Token A -> Token B -> Token A
     * @param tokens Array of token addresses [tokenA, tokenB, tokenA]
     * @param routers Array of router addresses for each swap
     * @param amountIn Amount of tokenA to start with
     * @param minAmountOut Minimum amount of tokenA to receive (slippage protection)
     * @return profit The profit amount in tokenA
     */
    function executeArbitrage(
        address[] calldata tokens,
        address[] calldata routers,
        uint256 amountIn,
        uint256 minAmountOut
    ) external nonReentrant onlyOwner returns (uint256 profit) {
        require(tokens.length == 3, "Invalid token path length");
        require(routers.length == 2, "Invalid router count");
        require(tokens[0] == tokens[2], "First and last token must match");
        require(amountIn > 0, "Amount must be positive");

        address tokenIn = tokens[0];
        address tokenMid = tokens[1];

        // Verify routers are approved
        require(approvedRouters[routers[0]], "Router 0 not approved");
        require(approvedRouters[routers[1]], "Router 1 not approved");

        // Transfer input tokens from caller
        IERC20(tokenIn).transferFrom(msg.sender, address(this), amountIn);

        uint256 balanceBefore = IERC20(tokenIn).balanceOf(address(this));

        // Approve routers
        _approveRouter(tokenIn, routers[0], amountIn);

        // First swap: tokenA -> tokenB on DEX1
        address[] memory path1 = new address[](2);
        path1[0] = tokenIn;
        path1[1] = tokenMid;

        uint256[] memory amounts1 = IUniswapV2Router(routers[0]).swapExactTokensForTokens(
            amountIn,
            0, // We'll check total slippage at the end
            path1,
            address(this),
            block.timestamp
        );

        uint256 midAmount = amounts1[1];

        // Approve second router
        _approveRouter(tokenMid, routers[1], midAmount);

        // Second swap: tokenB -> tokenA on DEX2
        address[] memory path2 = new address[](2);
        path2[0] = tokenMid;
        path2[1] = tokenIn;

        uint256[] memory amounts2 = IUniswapV2Router(routers[1]).swapExactTokensForTokens(
            midAmount,
            minAmountOut,
            path2,
            address(this),
            block.timestamp
        );

        uint256 amountOut = amounts2[1];

        // Calculate profit
        require(amountOut >= minAmountOut, "Slippage too high");
        require(amountOut > amountIn, "No profit");

        profit = amountOut - amountIn;

        // Transfer profit to recipient
        IERC20(tokenIn).transfer(profitRecipient, profit);

        // Return original capital to caller
        IERC20(tokenIn).transfer(msg.sender, amountIn);

        emit ArbitrageExecuted(tokenIn, tokenMid, amountIn, profit, block.timestamp);
    }

    /**
     * @notice Execute triangular arbitrage: Token A -> Token B -> Token C -> Token A
     * @param tokens Array of token addresses [tokenA, tokenB, tokenC, tokenA]
     * @param routers Array of router addresses for each swap
     * @param amountIn Amount of tokenA to start with
     * @param minAmountOut Minimum amount of tokenA to receive
     * @return profit The profit amount in tokenA
     */
    function executeTriangularArbitrage(
        address[] calldata tokens,
        address[] calldata routers,
        uint256 amountIn,
        uint256 minAmountOut
    ) external nonReentrant onlyOwner returns (uint256 profit) {
        require(tokens.length == 4, "Invalid token path length");
        require(routers.length == 3, "Invalid router count");
        require(tokens[0] == tokens[3], "First and last token must match");
        require(amountIn > 0, "Amount must be positive");

        address tokenIn = tokens[0];

        // Transfer input tokens from caller
        IERC20(tokenIn).transferFrom(msg.sender, address(this), amountIn);

        uint256 currentAmount = amountIn;

        // Execute three swaps
        for (uint256 i = 0; i < 3; i++) {
            require(approvedRouters[routers[i]], "Router not approved");

            address tokenFrom = tokens[i];
            address tokenTo = tokens[i + 1];

            _approveRouter(tokenFrom, routers[i], currentAmount);

            address[] memory path = new address[](2);
            path[0] = tokenFrom;
            path[1] = tokenTo;

            uint256[] memory amounts = IUniswapV2Router(routers[i]).swapExactTokensForTokens(
                currentAmount,
                0,
                path,
                address(this),
                block.timestamp
            );

            currentAmount = amounts[1];
        }

        uint256 amountOut = currentAmount;

        // Calculate profit
        require(amountOut >= minAmountOut, "Slippage too high");
        require(amountOut > amountIn, "No profit");

        profit = amountOut - amountIn;

        // Transfer profit to recipient
        IERC20(tokenIn).transfer(profitRecipient, profit);

        // Return original capital to caller
        IERC20(tokenIn).transfer(msg.sender, amountIn);

        emit ArbitrageExecuted(tokenIn, tokens[1], amountIn, profit, block.timestamp);
    }

    /**
     * @notice Simulate arbitrage without executing (view function for testing)
     * @param tokens Array of token addresses
     * @param routers Array of router addresses
     * @param amountIn Amount to simulate
     * @return expectedOut Expected output amount
     */
    function simulateArbitrage(
        address[] calldata tokens,
        address[] calldata routers,
        uint256 amountIn
    ) external view returns (uint256 expectedOut) {
        require(tokens.length >= 3, "Invalid token path");
        require(routers.length == tokens.length - 1, "Invalid router count");

        uint256 currentAmount = amountIn;

        for (uint256 i = 0; i < routers.length; i++) {
            address[] memory path = new address[](2);
            path[0] = tokens[i];
            path[1] = tokens[i + 1];

            uint256[] memory amounts = IUniswapV2Router(routers[i]).getAmountsOut(currentAmount, path);
            currentAmount = amounts[1];
        }

        expectedOut = currentAmount;
    }

    /**
     * @notice Approve a router to spend tokens
     * @param token Token to approve
     * @param router Router address
     * @param amount Amount to approve
     */
    function _approveRouter(address token, address router, uint256 amount) private {
        uint256 allowance = IERC20(token).allowance(address(this), router);
        if (allowance < amount) {
            IERC20(token).approve(router, MAX_INT);
        }
    }

    /**
     * @notice Add approved router
     * @param router Router address to approve
     */
    function approveRouter(address router) external onlyOwner {
        require(router != address(0), "Invalid router");
        approvedRouters[router] = true;
    }

    /**
     * @notice Remove approved router
     * @param router Router address to remove
     */
    function revokeRouter(address router) external onlyOwner {
        approvedRouters[router] = false;
    }

    /**
     * @notice Add approved token
     * @param token Token address to approve
     */
    function approveToken(address token) external onlyOwner {
        require(token != address(0), "Invalid token");
        approvedTokens[token] = true;
    }

    /**
     * @notice Update profit recipient
     * @param newRecipient New profit recipient address
     */
    function setProfitRecipient(address newRecipient) external onlyOwner {
        require(newRecipient != address(0), "Invalid recipient");
        profitRecipient = newRecipient;
    }

    /**
     * @notice Emergency withdraw tokens
     * @param token Token to withdraw
     * @param amount Amount to withdraw
     */
    function emergencyWithdraw(address token, uint256 amount) external onlyOwner {
        IERC20(token).transfer(owner(), amount);
        emit EmergencyWithdraw(token, amount);
    }

    /**
     * @notice Emergency withdraw ETH
     */
    function emergencyWithdrawETH() external onlyOwner {
        payable(owner()).transfer(address(this).balance);
    }

    /**
     * @notice Receive ETH
     */
    receive() external payable {}
}
